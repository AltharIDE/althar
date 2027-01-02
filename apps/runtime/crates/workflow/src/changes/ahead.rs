//! What a task's branch has that its pull request doesn't, and the pushes its lead asked the person for (`aheadOf`,
//! `movedAsked`, `pushedAsked`, packages/runtime/src/workflow/changes/changeHost.ts).

use std::path::Path;

use althar_git::GitFailed;
use althar_record::json::{Json, sha256_hex};
use althar_record::{Writing, fields};
use althar_rt_store::ActError;
use althar_rt_store::items::update_item;

use super::kept::{Asked, asked_of};
use super::lead::{Told, led};
use super::pushed::behind_any;
use super::records::Link;
use super::turns::Listening;
use crate::failed::Failed;

/// How many of its commits a push the lead asked for shows.
const COMMITS_SHOWN: usize = 20;

/// What a task's branch has that its pull request doesn't.
#[derive(Debug, PartialEq)]
pub(super) struct Ahead {
    /// The branch's head.
    pub head: String,
    pub standing: Standing,
}

#[derive(Debug, PartialEq)]
pub(super) enum Standing {
    /// The remote's branch is on a commit the worktree doesn't know, pushed from elsewhere.
    Behind,
    /// The worktree knows none of what the pull request has.
    Unknown,
    /// The branch no longer has what the pull request has, so a push would need forcing.
    Rewritten,
    Ahead {
        from: String,
        count: u64,
        /// The first few, oldest first: each its short name and its subject.
        commits: Vec<Json>,
    },
}

impl Standing {
    /// Why it can't go up; none where it can.
    fn blocked(&self) -> Option<&'static str> {
        match self {
            Self::Behind => Some("behind"),
            Self::Unknown => Some("unknown"),
            Self::Rewritten => Some("rewritten"),
            Self::Ahead { .. } => None,
        }
    }
}

impl Listening {
    /// What a task's branch has that its pull request doesn't, as a push the lead asks for shows it. What the pull request has
    /// is the latest of what is known of it that the worktree knows, never an older commit behind it: the remote's branch as the
    /// remote says now (`tip`), else, in `known`, the pull request's head as its host says, the commit Althar last pushed, and
    /// its head as last seen, in that order.
    pub(super) async fn ahead_of(
        &self,
        path: &Path,
        tip: Option<&str>,
        known: &[Option<&str>],
    ) -> Result<Ahead, GitFailed> {
        self.ahead_at(path, "HEAD", tip, known).await
    }

    /// What it has as it stood `at` a commit of it, whatever it has since.
    pub(super) async fn ahead_at(
        &self,
        path: &Path,
        at: &str,
        tip: Option<&str>,
        known: &[Option<&str>],
    ) -> Result<Ahead, GitFailed> {
        let git = &self.git;
        let mut revisions = vec![at];
        revisions.extend(tip);
        revisions.extend(known.iter().flatten());
        let mut found = git.commits_of(path, &revisions).await.into_iter();
        let head = match found.next().flatten() {
            Some(head) => head,
            None => git.commit_of(path, at).await?,
        };
        let latest = found.flatten().next();
        let stands = |head, standing| Ok(Ahead { head, standing });
        if tip.is_some() && latest.as_deref() != tip {
            return stands(head, Standing::Behind);
        }
        let Some(latest) = latest else {
            return stands(head, Standing::Unknown);
        };
        for from in self.memory.made_from(&latest).await {
            if !git.is_under(path, &from, &head).await {
                continue;
            }
            let count = git.count_between(path, &from, &head).await?;
            let listed = match count {
                0 => String::new(),
                _ => git.log_between(path, &from, &head, "%h%x1f%s").await?,
            };
            let shown = listed
                .split('\n')
                .filter_map(|line| line.split_once('\x1f'));
            let commits = shown
                .take(COMMITS_SHOWN)
                .map(|(sha, subject)| fields! { "sha" => sha, "subject" => subject })
                .collect();
            let ahead = Standing::Ahead {
                from,
                count,
                commits,
            };
            return stands(head, ahead);
        }
        stands(head, Standing::Rewritten)
    }

    async fn asked(&self, task_id: &str, url: &str) -> Result<Vec<Asked>, Failed> {
        let (task, at) = (task_id.to_owned(), url.to_owned());
        let asked = self.read(move |connection| asked_of(connection, &task, &at));
        Ok(asked.await?)
    }

    /// Whether what a push the lead asked for showed is on any of `tips`, as it was or as crediting made it again: either may be
    /// what the branch has now.
    async fn is_on(&self, asked: &Asked, path: &Path, tips: &[&str]) -> bool {
        let head = asked.content.text_of("head").unwrap_or_default();
        let commits = self.memory.as_credited(head).await;
        let commits: Vec<&str> = commits.iter().map(String::as_str).collect();
        behind_any(&self.git, path, &commits, tips).await
    }

    /// The branch moved since the person saw a push the lead asked for, so what it showed isn't on it any more: it shows what is
    /// on it now, for the person to look at again, and pushes that; or why that can't go up.
    pub(super) async fn moved_asked(
        &self,
        (task_id, url): (&str, &str),
        path: &Path,
        tip: Option<&str>,
        known: &[Option<&str>],
    ) -> Result<(), Failed> {
        let mut moved = Vec::new();
        for asked in self.asked(task_id, url).await? {
            if !self.is_on(&asked, path, &["HEAD"]).await {
                moved.push(asked.id);
            }
        }
        if moved.is_empty() {
            return Ok(());
        }
        let Ahead { head, standing } = self.ahead_of(path, tip, known).await?;
        let blocked = standing.blocked();
        let (count, commits) = match standing {
            Standing::Ahead { count, commits, .. } => (count, commits),
            _ => (0, Vec::new()),
        };
        let (task, url) = (task_id.to_owned(), url.to_owned());
        let showing = move |writing: &Writing<'_>| {
            let asked =
                writing.read(|connection| Ok::<_, ActError>(asked_of(connection, &task, &url)?))?;
            for mut one in asked.into_iter().filter(|one| moved.contains(&one.id)) {
                one.content.set("moved", true);
                one.content.set("head", head.as_str());
                one.content.set("commits", commits.clone());
                one.content.set("count", count as i64);
                one.content.set("blocked", blocked);
                update_item(writing, &one.project_id, &one.id, &one.content)?;
            }
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, showing).await?)
    }

    /// Of the pushes the lead asked for, those that are on what the person `pushed`: the commit they saw, and what crediting made
    /// of it.
    pub(super) async fn asked_for(
        &self,
        (task_id, url): (&str, &str),
        path: &Path,
        pushed: &[&str],
    ) -> Result<Vec<Asked>, Failed> {
        let mut went = Vec::new();
        for asked in self.asked(task_id, url).await? {
            if self.is_on(&asked, path, pushed).await {
                went.push(asked);
            }
        }
        Ok(went)
    }

    /// The lead hears the person pushed what it asked them to: news that needs nothing of it, read with its next turn. Told by a
    /// command made of what it asked, so one told of it, whose push a stop kept from the record, isn't told again.
    pub(super) async fn tell_pushed(&self, link: &Link, went: &[Asked]) -> Result<(), Failed> {
        if went.is_empty() || !self.lead.hears() {
            return Ok(());
        }
        let task = link.task_id.clone();
        let led = self.read(move |connection| led(connection, &task)).await?;
        let Some((thread_id, _)) =
            led.filter(|(_, state)| matches!(state.as_str(), "open" | "done"))
        else {
            return Ok(());
        };
        let told = went.iter().map(|asked| {
            let to = asked.content.text_of("where").unwrap_or_default();
            match asked.content.get("count") {
                Some(Json::Number(1.0)) => format!(
                    "The person pushed your commit to {to}, as you asked: the pull request has it now."
                ),
                count => {
                    let count = count.map(Json::text).unwrap_or_default();
                    format!(
                        "The person pushed your {count} commits to {to}, as you asked: the pull request has them now."
                    )
                }
            }
        });
        let ids: Vec<&str> = went.iter().map(|asked| asked.id.as_str()).collect();
        let by = sha256_hex(&format!("told pushed\0{}\0{}", link.id, ids.join("\0")));
        let told = Told {
            command_id: format!("cmd_{}", &by[..32]),
            actor_id: None,
            thread_id,
            about: ("heard", link.id.clone()),
            attempt: None,
            body: told.collect::<Vec<_>>().join("\n\n"),
            note: true,
        };
        self.lead.tell(told).await?;
        Ok(())
    }
}
