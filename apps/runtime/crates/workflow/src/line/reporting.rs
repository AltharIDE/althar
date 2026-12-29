//! Whether a step's checks have all reported at its head, and one its host has in hand is taken out of there before it is said
//! not merged (`unreported`, `firstThere`, `headBefore`, `look`, packages/runtime/src/coordinator/mergeLine.ts).

use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeRequest, ChangeState, MergeRules, RequiredChecks};
use althar_kit::js::date_parse;
use althar_record::fields;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::checks::ChecksSum;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use super::Line;
use super::entries::Entry;
use super::look::{CHECKS_APPEAR, Look, Next, On, Read, millis};
use super::press::subject;
use super::words::{not_merged, short};
use crate::errands::taking::Now;
use crate::failed::Failed;

/// Whether its host has it in its queue or train, or set to auto-merge.
pub fn is_held(change: &ChangeRequest) -> bool {
    change.state == ChangeState::Open
        && (change.queued == Some(true) || change.auto_merge == Some(true))
}

/// Commits told of a pull request by its task's link, as those kinds of note have them, the last first.
fn told(
    connection: &althar_record::rusqlite::Connection,
    (project_id, url): (&str, &str),
    kinds: [&str; 2],
) -> Result<Vec<(String, String)>, ReadError> {
    let said: Vec<(String, String)> = rows(
        connection,
        "SELECT o.payload, o.observed_at FROM observations o
            JOIN external_links l ON l.id = o.subject_id AND o.subject_type = 'external_link'
            WHERE l.project_id = ?1 AND lower(l.url) = ?2 AND o.kind IN (?3, ?4) ORDER BY o.rowid DESC",
        (project_id, url.to_lowercase(), kinds[0], kinds[1]),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let sha = |payload: &str| {
        let said: serde_json::Value = serde_json::from_str(payload).ok()?;
        said.get("sha")?.as_str().map(str::to_owned)
    };
    let all = said.into_iter();
    Ok(all
        .filter_map(|(said, at)| Some((sha(&said)?, at)))
        .collect())
}

impl Line {
    /// A step as it is now, in the line `line` has. One that would end or step out of line while its host still has the merge
    /// Althar asked for, in its queue or by auto-merge, is taken out there first: nothing says it isn't merged while its host
    /// may merge it.
    pub(super) async fn look(
        &self,
        project_id: &str,
        entry: &Entry,
        line: &[Entry],
    ) -> Result<Look, Failed> {
        let seen = self.look_at(project_id, entry, line).await?;
        let over = match seen.next {
            Next::Settle => seen.now != Now::Done,
            Next::Red { .. } | Next::Held | Next::Conflict => true,
            Next::Stuck { passing } => !passing,
            _ => false,
        };
        if !over || !is_held(&seen.change) || self.notes(entry).await?.in_flight().is_none() {
            return Ok(seen);
        }
        let its = host_name(seen.host.as_ref());
        let reason = format!(
            "{} {its} still has it set to merge: Althar takes it out first.",
            seen.said()
        );
        let why = not_merged(&seen, &entry.branch).unwrap_or_else(|| seen.why.clone());
        Ok(Look {
            now: Now::Waiting,
            next: Next::Withdraw,
            why,
            by: None,
            ..seen.because(reason)
        })
    }

    /// When a head was first there: as its push was recorded, or as the line first read it.
    pub(super) async fn first_there(
        &self,
        project_id: &str,
        entry: &Entry,
        head: &str,
    ) -> Result<String, Failed> {
        let (its, id) = (subject(&entry.target), format!("head:{head}"));
        let said = fields! { "head" => head };
        self.note(project_id, its.clone(), "head", id, said).await?;
        let notes = self.notes_on(its).await?;
        let read = notes
            .all("head")
            .find(|note| note.text("head") == Some(head));
        let read = read.map(|note| note.at.clone());
        let (project, url) = (project_id.to_owned(), entry.target.clone());
        let pushes = self.read(move |connection| told(connection, (&project, &url), ["pushed"; 2]));
        let mut pushes = pushes.await?.into_iter().rev();
        let pushed = pushes.find(|(sha, _)| sha == head).map(|(_, at)| at);
        let first = [pushed, read].into_iter().flatten().min();
        Ok(first.unwrap_or_else(|| self.timestamp()))
    }

    /// The head before this one that had checks: as the line read it, or as its task follows the pull request.
    async fn head_before(
        &self,
        project_id: &str,
        entry: &Entry,
        head: &str,
    ) -> Result<Option<String>, ReadError> {
        let notes = self.notes(entry).await?;
        let mut seen = notes.all("checks_seen").rev();
        if let Some(read) = seen.find_map(|note| note.text("head").filter(|one| *one != head)) {
            return Ok(Some(read.to_owned()));
        }
        let (project, url) = (project_id.to_owned(), entry.target.clone());
        let kinds = ["checks", "checks_running"];
        let heard = self.read(move |connection| told(connection, (&project, &url), kinds));
        let mut heard = heard.await?.into_iter().map(|(sha, _)| sha);
        Ok(heard.find(|sha| sha != head))
    }

    /// What still has to run at its head before it merges: each check its host requires, however long; else those that ran on
    /// the head before, which a quick one's pass says nothing of. Those have as long as checks take to appear, and one that
    /// never does is said, not merged past. A press on the head as it stood after that is the person's word for it.
    pub(super) async fn unreported(
        &self,
        (project_id, entry): (&str, &Entry),
        on: &Read,
        (sum, there): (&ChecksSum, &str),
        base: Option<&str>,
    ) -> Result<Option<Look>, Failed> {
        let Some(head) = on.change.head_sha.as_deref() else {
            return Ok(None);
        };
        let (name, at) = (&on.name, short(Some(head)));
        let based = |look: Look| match base {
            Some(base) => look.on(base),
            None => look,
        };
        let starting = |reason: String| {
            let waits = Next::Wait(On::ChecksStarting);
            Some(based(
                on.say(Now::Waiting, waits, "checks starting")
                    .because(reason),
            ))
        };
        let missing_of = |names: Vec<String>| {
            let listed = sum.list.as_deref().unwrap_or_default();
            let mut missing: Vec<String> = Vec::new();
            for name in names {
                if !missing.contains(&name) && !listed.iter().any(|check| check.name == name) {
                    missing.push(name);
                }
            }
            missing
        };
        let rules = match on.host.merge_rules(&on.repository, &on.change) {
            None => None,
            Some(asked) => match asked.await {
                Ok(rules) => Some(rules),
                Err(failed)
                    if matches!(
                        failed.reason,
                        Reason::Unreachable | Reason::RateLimited | Reason::InvalidResponse
                    ) =>
                {
                    return Err(failed.into());
                }
                Err(_) => None,
            },
        };
        if let Some(MergeRules {
            required_checks: RequiredChecks::Named(names),
            ..
        }) = rules
            && !names.is_empty()
        {
            let missing = missing_of(names).join(", ");
            return Ok(if missing.is_empty() {
                None
            } else {
                starting(format!(
                    "{name}’s required checks haven’t reported yet: {missing}."
                ))
            });
        }
        let since = date_parse(there).unwrap_or_default();
        let pressed = date_parse(&entry.created_at).unwrap_or_default();
        if entry.head == head && pressed - since >= millis(CHECKS_APPEAR) {
            return Ok(None);
        }
        let Some(before) = self.head_before(project_id, entry, head).await? else {
            return Ok(None);
        };
        let ran = match on.host.checks(&on.repository, &before, false).await {
            Ok(ran) => ran,
            Err(failed) if failed.reason == Reason::NotFound => Vec::new(),
            Err(failed) => return Err(failed.into()),
        };
        let missing = missing_of(ran.into_iter().map(|check| check.name).collect());
        if missing.is_empty() {
            return Ok(None);
        }
        let names = missing.join(", ");
        if self.now() - since < millis(CHECKS_APPEAR) {
            return Ok(starting(format!(
                "{name}’s checks haven’t all started at {at}: {names}."
            )));
        }
        let red = Next::Red {
            queue: false,
            cancelled: false,
        };
        let out = on.say(Now::Waiting, red, format!("checks missing at {at}"));
        let out = based(out.because(format!(
            "{name}’s checks didn’t all run at {at} ({names}): it steps out of line and goes back in once they pass."
        )));
        Ok(Some(Look { missing, ..out }))
    }
}
