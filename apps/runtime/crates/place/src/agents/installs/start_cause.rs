//! Why an agent couldn't start or carry on, where the reason is on this computer (packages/runtime/src/agents/installs/
//! startCause.ts): a file where it reads a folder, a folder it may not open, a read-only disk, settings that don't parse.
//! Read from what it said, and for Codex from its own log too, where its stream says only "internal error"; where it names no
//! path, the checkout is looked at for the file in the way.

use std::path::Path;

use althar_agents::failures::{
    LocalCause, LocalCauseKind, in_repository, local_cause_of, still_there, stray_in,
};
use althar_agents::system::{Computer, Variables};
use althar_git::said::{home_shortened, redacted};
use althar_kit::js::date_parse;
use althar_record::Lane;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use serde::Serialize;

use crate::agents::accounts::Accounts;
use crate::agents::{Base, off_thread};

/// A local cause found, in the window's words, and how it is known again on another task of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalFound {
    /// What is in the way.
    pub kind: LocalCauseKind,
    /// What the agent said, its own words.
    pub said: String,
    /// The path in full.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full: Option<String>,
    /// The path in the way, shortened to `~`, where there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// After "<agent> can't start: ", in a sentence.
    pub words: String,
    /// The same cause on another task: its kind and its path, or its words where it names none.
    pub key: String,
}

const fn word_of(kind: LocalCauseKind) -> &'static str {
    match kind {
        LocalCauseKind::NotAFolder => "not_a_folder",
        LocalCauseKind::IsAFolder => "is_a_folder",
        LocalCauseKind::NoPermission => "no_permission",
        LocalCauseKind::ReadOnly => "read_only",
        LocalCauseKind::Config => "config",
    }
}

/// The kind a cause's key starts with.
fn kind_of_key(key: &str) -> Option<LocalCauseKind> {
    use LocalCauseKind::{Config, IsAFolder, NoPermission, NotAFolder, ReadOnly};
    let word = key.split(':').next()?;
    let kinds = [NotAFolder, IsAFolder, NoPermission, ReadOnly, Config];
    kinds.into_iter().find(|kind| word_of(*kind) == word)
}

fn sentence(words: String) -> String {
    if words.ends_with(['.', '!', '?', '…']) {
        return words;
    }
    words + "."
}

/// A local cause in the window's words, after "<agent> can't start: ", its path shortened already.
pub fn local_words(cause: &LocalCause, home: &str) -> String {
    let said = redacted(&home_shortened(&cause.said, home));
    let Some(path) = cause.path.as_ref().map(|path| format!("`{path}`")) else {
        return sentence(match cause.kind {
            LocalCauseKind::NotAFolder => {
                format!("a file stands where it reads a folder ({said})")
            }
            LocalCauseKind::IsAFolder => format!("a folder stands where it reads a file ({said})"),
            LocalCauseKind::NoPermission => format!("it may not open a file it needs ({said})"),
            LocalCauseKind::ReadOnly => {
                format!("a file it writes is on a read-only disk ({said})")
            }
            LocalCauseKind::Config => format!("its settings can't be read: {said}"),
        });
    };
    match cause.kind {
        LocalCauseKind::NotAFolder => format!("{path} is a file, not a folder."),
        LocalCauseKind::IsAFolder => format!("{path} is a folder, not a file."),
        LocalCauseKind::NoPermission => format!("it may not open {path}."),
        LocalCauseKind::ReadOnly => format!("{path} is on a read-only disk."),
        LocalCauseKind::Config => sentence(format!("{path} can't be read: {said}")),
    }
}

/// What an agent said, read for a local cause, the checkout looked at where it names no path; `names` are the agent's own
/// folders in a project. Its key is the kind and the path within the repository (`not_a_folder:.codex`), so a tracked file
/// each worktree holds, or one at the checkout they share, is the same cause on every task of the project; else the path, or
/// its words. It reads the disk.
pub fn local_found_in(
    names: &[String],
    said: &str,
    folder: Option<&Path>,
    home: &str,
) -> Option<LocalFound> {
    let cause = local_cause_of(said)?;
    // A file in the way is the one to name, wherever the agent read: its own folder at the checkout's root, or along its path.
    let looked = matches!(
        cause.kind,
        LocalCauseKind::NotAFolder | LocalCauseKind::Config
    );
    let stray = (looked)
        .then(|| stray_in(names, folder, cause.path.as_deref(), Path::new(home)))
        .flatten()
        .map(|stray| stray.to_string_lossy().into_owned());
    let kind = match stray {
        Some(_) => LocalCauseKind::NotAFolder,
        None => cause.kind,
    };
    let full = stray.or(cause.path);
    let path = full.as_ref().map(|full| home_shortened(full, home));
    let within = full.as_ref().zip(folder).and_then(|(full, folder)| {
        let full = Path::new(full);
        (full.is_absolute())
            .then(|| in_repository(folder, full))
            .flatten()
    });
    let known = LocalCause {
        kind,
        said: cause.said,
        path,
    };
    let words = local_words(&known, home);
    let by = within.as_ref().or(known.path.as_ref());
    let key = format!("{}:{}", word_of(kind), by.unwrap_or(&known.said));
    Some(LocalFound {
        kind,
        said: known.said,
        full,
        path: known.path,
        words,
        key,
    })
}

/// The task's folder here, and its newest session of the agent: the agent's own id for it, its account, and when the turn
/// that failed began.
type Where = (
    Option<String>,
    Option<(Option<String>, Option<String>, Option<String>)>,
);

async fn where_it_ran(base: &Base, task_id: &str, agent_id: &str) -> Result<Where, ReadError> {
    let (task, agent) = (task_id.to_owned(), agent_id.to_owned());
    let device = base.instance.device_id.clone();
    let read = base.reads.run(Lane::Interactive, move |conn| {
        let folder = first(
            conn,
            "SELECT path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND state = 'ready'
              ORDER BY created_at, rowid LIMIT 1",
            [&task, &device],
            |row| row.get(0),
        )?;
        let session = first(
            conn,
            "SELECT s.external_session_id, s.account_id,
                (SELECT MAX(d.requested_at) FROM turn_deliveries d WHERE d.thread_id = s.thread_id) AS turn_at
              FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
              WHERE t.task_id = ?1 AND s.agent_id = ?2
              ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1",
            [&task, &agent],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        Ok((folder, session))
    });
    read.await
}

/// The local cause of a task's agent's failure, where there is one: from what it said, and its own log of the session it has
/// on the task where it keeps one (Codex's), since the turn that failed began, read as the account's sessions run, with the
/// task's folder here to look in. None where none is found, or it can't be looked for.
pub async fn diagnose(
    base: &Base,
    accounts: &Accounts,
    task_id: &str,
    agent_id: &str,
    said: &str,
) -> Option<LocalFound> {
    match looked_for(base, accounts, task_id, agent_id, said).await {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(%error, "Could not look for an agent’s local cause");
            None
        }
    }
}

async fn looked_for(
    base: &Base,
    accounts: &Accounts,
    task_id: &str,
    agent_id: &str,
    said: &str,
) -> Result<Option<LocalFound>, ActError> {
    let (folder, session) = where_it_ran(base, task_id, agent_id).await?;
    let agent = base.agents.find(agent_id);
    // Its own log of this session since its last turn began, where it keeps one: an earlier turn's error, put right since, is
    // no reason now.
    let turn =
        session.and_then(|(thread, account, at)| Some((thread?, account, date_parse(&at?)?)));
    let turn = turn.filter(|_| {
        agent
            .as_ref()
            .is_some_and(|agent| agent.strategy.has_session_log())
    });
    let logged = match turn {
        None => None,
        Some((thread, account, since)) => {
            let env = match account {
                Some(id) => accounts.get(&id).await.ok(),
                None => None,
            };
            let env = env.map_or_else(Variables::none, |account| accounts.env(&account));
            Some((env, thread, since))
        }
    };
    let (said, computer) = (said.to_owned(), base.computer.clone());
    let found = off_thread(move || {
        let computer: &Computer = &computer;
        let log = agent.as_ref().zip(logged);
        let log = log.map(|(agent, (env, thread, since))| {
            agent.strategy.session_log(computer, &env, &thread, since)
        });
        let all = [said, log.unwrap_or_default()];
        let all: Vec<String> = all.into_iter().filter(|one| !one.is_empty()).collect();
        let names = agent.map(|agent| agent.project_folders.clone());
        local_found_in(
            &names.unwrap_or_default(),
            &all.join("\n"),
            folder.as_deref().map(Path::new),
            &computer.home,
        )
    });
    Ok(found.await)
}

/// Whether the checkout can show a cause gone: a file where a folder is read, or the other way round, at a path.
pub fn cause_known(key: &str) -> bool {
    matches!(
        kind_of_key(key),
        Some(LocalCauseKind::NotAFolder | LocalCauseKind::IsAFolder)
    )
}

/// As [`cause_gone`], off the threads that answer.
pub async fn has_gone(base: &Base, key: &str, path: Option<&str>) -> bool {
    let (key, path) = (key.to_owned(), path.map(str::to_owned));
    let computer = base.computer.clone();
    off_thread(move || cause_gone(&key, path.as_deref(), &computer.home)).await
}

/// Whether a cause the checkout can show is gone: the path in the way is a folder now, or not there. It reads the disk.
pub fn cause_gone(key: &str, path: Option<&str>, home: &str) -> bool {
    let (Some(kind), Some(path)) = (kind_of_key(key), path) else {
        return false;
    };
    let cause = LocalCause {
        kind,
        said: String::new(),
        path: Some(path.to_owned()),
    };
    still_there(&cause, Path::new(home)) == Some(false)
}
