//! What a task's lead is told of how its worktrees were set up (`toldOf`, packages/runtime/src/workspace/launches/setups.ts):
//! what ran and how it ended, and to get the folder ready and record what does, where nothing recorded did. A task's on a
//! worker is told by what runs there.

use althar_record::json::Json;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};
use rusqlite::Connection;

use super::{Inner, Setups, UNSET, on_a_worker};
use crate::projects::setup::recorded_of;

/// A worktree's setup, as its lead is told of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// The repository's name.
    pub name: String,
    /// What ran, or was copied; none where nothing was.
    pub command: Option<String>,
    pub code: Option<i64>,
    pub timed_out: bool,
    pub last: Option<String>,
    pub missing: Vec<String>,
    /// Whether it ran the setup recorded for the repository.
    pub recorded: bool,
    /// Whether that one is the person's own edit, not a lead's.
    pub by_person: bool,
    pub checkout: Option<String>,
}

impl Setups {
    /// What the task's lead is told of how its worktrees were set up; none where none is yet.
    pub async fn told(&self, task_id: &str) -> Option<String> {
        let told = self.0.told(task_id).await;
        told.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read how a task’s worktrees were set up");
            None
        })
    }
}

impl Inner {
    async fn told(&self, task_id: &str) -> Result<Option<String>, ActError> {
        let (device_id, task_id) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = move |connection: &Connection| set_up_of(connection, &device_id, &task_id);
        let all = self.reads.run(Lane::Interactive, read).await?;
        Ok((!all.is_empty()).then(|| told_of(&all)))
    }
}

/// Each of a task's worktrees on this computer that is set up, with how it went.
fn set_up_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Told>, ReadError> {
    if on_a_worker(connection, task_id)? {
        return Ok(Vec::new());
    }
    let all = rows(
        connection,
        &format!("SELECT b.display_name, w.setup, b.recorded_setup,
          (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ?2)
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL
          AND NOT {UNSET}
        ORDER BY b.created_at, b.rowid"),
        (task_id, device_id),
        |row| {
            let recorded = recorded_of(row.get::<_, Option<String>>(2)?.as_deref());
            let told = Told {
                name: row.get(0)?,
                recorded: recorded.is_some(),
                by_person: recorded.is_some_and(|one| one.task_id.is_none()),
                checkout: row.get(3)?,
                ..Told::default()
            };
            Ok((row.get::<_, String>(1)?, told))
        },
    )?;
    let read = |(kept, told): (String, Told)| {
        let unreadable = |reason: String| ReadError::Unreadable {
            what: "a worktree's setup".to_owned(),
            reason,
        };
        let kept = Json::parse(&kept).map_err(|error| unreadable(error.to_string()))?;
        let text = |name: &str| kept.text_of(name).map(str::to_owned);
        let texts = |one: &Json| match one {
            Json::Text(text) => Some(text.clone()),
            _ => None,
        };
        let missing = match kept.get("missing") {
            Some(Json::List(missing)) => missing.iter().filter_map(texts).collect(),
            _ => Vec::new(),
        };
        Ok(Told {
            command: text("command"),
            code: match kept.get("code") {
                Some(Json::Number(code)) => Some(*code as i64),
                _ => None,
            },
            timed_out: matches!(kept.get("timedOut"), Some(Json::Bool(true))),
            last: text("last"),
            missing,
            ..told
        })
    };
    all.into_iter().map(read).collect()
}

/// How a setup that failed ended, in words for the lead; none for one that went through.
pub(super) fn how_it_failed(told: &Told) -> Option<String> {
    let ended = match told.code {
        _ if told.command.is_none() => return None,
        _ if told.timed_out => Some("it ran out of time and was stopped".to_owned()),
        None => Some("it didn't finish".to_owned()),
        Some(0) => None,
        Some(code) => Some(format!("it failed with exit code {code}")),
    };
    let missing = told.missing.iter().map(|path| format!("`{path}`"));
    let missing: Vec<String> = missing.collect();
    let copied = (!missing.is_empty()).then(|| format!("couldn't copy {}", missing.join(", ")));
    match (ended, copied) {
        (Some(ended), Some(copied)) => Some(format!("{ended}, and {copied}")),
        (None, Some(copied)) => Some(format!("it {copied}")),
        (ended, None) => ended,
    }
}

/// What a lead is told of how its task's worktrees were set up, each by name where there are several.
pub fn told_of(each: &[Told]) -> String {
    let several = each.len() > 1;
    let said = each.iter().flat_map(|one| {
        let place = if several {
            format!("{}'s worktree", one.name)
        } else {
            "the worktree".to_owned()
        };
        [ran(one, &place), asked(one, &place, several)]
    });
    let said: Vec<String> = said.flatten().collect();
    said.join("\n\n")
}

/// What ran, and how it ended; none where nothing did.
fn ran(one: &Told, place: &str) -> Option<String> {
    let command = one.command.as_deref()?;
    let how = if one.recorded {
        "the repository's recorded setup".to_owned()
    } else {
        format!("`{command}`")
    };
    let set_up = format!("When {place} was made, Althar set it up with {how}, and");
    let Some(failed) = how_it_failed(one) else {
        return Some(format!(
            "{set_up} that went through: what it installs and copies is there, so don't run it again."
        ));
    };
    let last = one.last.as_ref().map_or_else(String::new, |last| {
        format!(" What it did, and the end of what it printed:\n```\n{last}\n```")
    });
    Some(format!("{set_up} {failed}.{last}"))
}

/// What the lead is asked to do about it; nothing where a recorded setup went through.
fn asked(one: &Told, place: &str, several: bool) -> Option<String> {
    if one.recorded {
        how_it_failed(one)?;
        return Some(if one.by_person {
            format!(
                "See why first, then get {place} ready yourself. The person edited this setup themselves, so Althar asks them before record_setup replaces it: record the setup that works with record_setup, and wait for their answer."
            )
        } else {
            format!(
                "See why first, then get {place} ready yourself, and record the setup that works with record_setup: it replaces the one that failed, for every later task."
            )
        });
    }
    let repository = if several { &one.name } else { "the repository" };
    let from = match &one.checkout {
        Some(checkout) => format!("the person's checkout at {checkout}"),
        None => "the person's checkout".to_owned(),
    };
    Some(format!(
        "No setup is recorded for {repository} yet, so get {place} ready to work in before anything else: install what it needs, its dependencies and what its tools download (Electron's build, Playwright's browsers), and copy the ignored files it needs from {from}, such as `.env`, by naming them to record_setup. Then record what worked with record_setup, or that it needs nothing, so Althar gets every later task's folder ready the same way before its lead starts; where it starts something outside the folder, such as a Compose stack, record what undoes it as its teardown."
    ))
}
