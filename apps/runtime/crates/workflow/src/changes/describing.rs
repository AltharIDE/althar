//! What a pull request of a task's says, read from its thread (`followUpOf`, packages/runtime/src/workflow/changes/
//! changePublishing.ts; `bodyFor`, changes.ts): the lead's own words where it gave some, since the last one where it is a
//! next.

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_kit::js::{length, trim};
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Params};
use althar_rt_place::code_hosts::credit::without_agent_credit;
use althar_rt_place::code_hosts::pull_request_words::{
    FollowUp, Issue, ReviewShown, Saying, body_of,
};
use althar_rt_place::settings;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::task_title::TITLE_LENGTH;

use super::follow_up_words::{FixCommit, answers_of, follow_up_body, follow_up_words};
use super::publishing::{After, Row};
use super::turns::Listening;
use crate::failed::Failed;

/// What a next pull request says of itself.
pub(super) struct Following {
    /// What it does, after the name of the one it follows; none where nothing says.
    pub words: Option<String>,
    pub body: FollowUp,
}

/// What a pull request's description is written from.
pub(super) struct Describing<'a> {
    pub issues: &'a [Issue],
    pub template: Option<&'a str>,
    /// Only what came after it counts, for a next one.
    pub since: Option<&'a str>,
    pub review: Option<&'a ReviewShown>,
    pub follow_up: Option<&'a FollowUp>,
}

/// What a task's thread says of its work.
#[derive(Default)]
struct Said {
    lead: Option<String>,
    written: Option<String>,
    built: Option<String>,
    automation: Option<String>,
    credit: bool,
}

fn text_of(
    connection: &Connection,
    query: &'static str,
    params: impl Params,
) -> Result<Option<String>, ReadError> {
    let found: Option<Option<String>> = first(connection, query, params, |row| row.get(0))?;
    Ok(found.flatten())
}

/// What the task built, as its lead last said it.
fn built_of(
    connection: &Connection,
    thread_id: &str,
    since: Option<&str>,
) -> Result<Option<String>, ReadError> {
    let reported: Vec<String> = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
        AND step IN ('implement', 'settle') AND (?2 IS NULL OR created_at > ?2)
      ORDER BY sequence",
        (thread_id, since),
        |row| row.get(0),
    )?;
    let said = reported.iter().rev().find_map(|content| {
        let content = Json::parse(content).ok()?;
        let built = trim(content.text_of("built")?).to_owned();
        (!built.is_empty()).then_some(built)
    });
    Ok(said)
}

fn said_in(
    connection: &Connection,
    (thread_id, slug): (&str, &str),
    since: Option<&str>,
) -> Result<Said, ReadError> {
    Ok(Said {
        lead: text_of(
            connection,
            "SELECT json_extract(content, '$.summary') AS summary FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
              AND step IN ('implement', 'settle') AND (?2 IS NULL OR created_at > ?2) ORDER BY sequence DESC LIMIT 1",
            (thread_id, since),
        )?,
        // The lead's latest description, for this repository: settling that changed the work may have written it again.
        written: text_of(
            connection,
            "SELECT json_extract(content, '$.descriptions.' || json_quote(?2)) AS text FROM thread_items
            WHERE thread_id = ?1 AND kind = 'step_result'
              AND json_extract(content, '$.descriptions.' || json_quote(?2)) IS NOT NULL AND (?3 IS NULL OR created_at > ?3)
            ORDER BY sequence DESC LIMIT 1",
            (thread_id, slug, since),
        )?,
        built: built_of(connection, thread_id, since)?,
        // An automation's run is signed with its name.
        automation: text_of(
            connection,
            "SELECT d.name FROM threads h JOIN automation_occurrences o ON o.task_id = h.task_id
            JOIN automations a ON a.id = o.automation_id JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
            WHERE h.id = ?1 LIMIT 1",
            [thread_id],
        )?,
        credit: settings::switches(connection)?.co_author.on,
    })
}

/// The commits a log listed, each with what its message says below its subject.
fn fixes_in(listed: &str) -> Vec<FixCommit> {
    let entries = listed.split('\x1e').map(trim);
    let entries = entries.filter(|entry| !entry.is_empty());
    let fix = |entry: &str| {
        let (subject, body) = entry.split_once('\x1f').unwrap_or((entry, ""));
        FixCommit {
            subject: subject.to_owned(),
            body: body.to_owned(),
        }
    };
    entries.map(fix).collect()
}

impl Listening {
    /// The agents' names, whose own credit stays out of what goes to a host.
    pub(super) fn agent_names(&self) -> Vec<String> {
        let agents = self.agents.all().into_iter();
        agents.map(|agent| agent.entry().name.clone()).collect()
    }

    /// The description of a repository's pull request.
    pub(super) async fn body_for(&self, row: &Row, of: Describing<'_>) -> Result<String, Failed> {
        let (thread, slug) = (row.thread_id.clone(), row.slug.clone());
        let since = of.since.map(str::to_owned);
        let read =
            self.read(move |connection| said_in(connection, (&thread, &slug), since.as_deref()));
        let said = read.await?;
        // An agent may sign what it writes as it signs a commit; that stays here too.
        let agents = self.agent_names();
        let plain = |text: Option<String>| text.map(|text| without_agent_credit(&text, &agents));
        let (written, built, lead) = (plain(said.written), plain(said.built), plain(said.lead));
        Ok(body_of(&Saying {
            written: written.as_deref(),
            built: built.as_deref(),
            lead: lead.as_deref(),
            // Its finding and commits come first where it answers one: the lead's summary of the task doesn't say why this exists.
            follow_up: of.follow_up,
            issues: of.issues,
            template: of.template,
            credit: said.credit,
            automation: said.automation.as_deref(),
            review: of.review,
        }))
    }

    /// What a task's next pull request says of itself: which one it follows (ADR-034), and what it does, in its own words, not
    /// the task's, which say what the first one did. `key` is its issue's, which its title has already.
    pub(super) async fn follow_up_of(
        &self,
        row: &Row,
        after: &After,
        key: Option<&str>,
    ) -> Result<Option<Following>, Failed> {
        let Some(last) = &after.change else {
            return Ok(None);
        };
        let (thread, url) = (row.thread_id.clone(), last.url().to_owned());
        let since = after.opened_at.clone();
        let read = self.read(move |connection| {
            let findings = text_of(
                connection,
                "SELECT json_extract(content, '$.fixing.findings') AS findings FROM thread_items
            WHERE thread_id = ?1 AND kind = 'notice' AND json_extract(content, '$.fixing.url') = ?2
              AND (?3 IS NULL OR created_at > ?3)
            ORDER BY sequence DESC LIMIT 1",
                (&thread, &url, &since),
            )?;
            let titled = text_of(
                connection,
                "SELECT json_extract(content, '$.title') AS text FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
              AND json_extract(content, '$.title') IS NOT NULL AND (?2 IS NULL OR created_at > ?2)
            ORDER BY sequence DESC LIMIT 1",
                (&thread, &since),
            )?;
            Ok((findings, titled))
        });
        let (findings, titled) = read.await?;
        let findings = answers_of(findings.as_deref());
        let commits = self.commits_said(&row.path, &after.commits).await;
        let agents = self.agent_names();
        let written = titled.map(|titled| without_agent_credit(&titled, &agents));
        let (_, number) = last.called();
        // A fix of what a review found is named for its commit or its finding; other work after a merge keeps the task's own title.
        let fixes = if findings.is_empty() {
            &[][..]
        } else {
            &commits
        };
        let room = TITLE_LENGTH.saturating_sub(length(&format!("After {number}: ")));
        let said = (written.as_deref(), (fixes, &findings[..]));
        let words = follow_up_words(said.0, said.1, (&agents, key), room);
        let closed = last.state() == ChangeState::Closed;
        Ok(Some(Following {
            words,
            body: FollowUp {
                text: follow_up_body((&number, closed), &findings, &commits),
                answers: !findings.is_empty(),
            },
        }))
    }

    /// What commits say, in the order given; nothing, where git can't.
    async fn commits_said(&self, path: &Path, commits: &[String]) -> Vec<FixCommit> {
        if commits.is_empty() {
            return Vec::new();
        }
        let args = ["log", "--no-walk=unsorted", "--format=%s%x1f%b%x1e"];
        let args = args.into_iter().chain(commits.iter().map(String::as_str));
        fixes_in(&self.git.git(path, args).await.unwrap_or_default())
    }
}
