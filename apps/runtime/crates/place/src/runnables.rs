//! How a project runs, as it is kept (packages/runtime/src/workspace/launches/launches.ts: `keepRunnable`, `dropRunnable`,
//! `orderRunnables`): commands by name, each its repository's, in the person's order. A run of one is a process's, and
//! comes with those.

use althar_domain::{AggregateType, kinds};
use althar_kit::errors::{ErrorCode, LaunchRefusedWhy};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::ledger::Table;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_store::device::this_device;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance};

/// One of the project's repositories with a copy on this computer.
struct Binding {
    id: String,
    slug: String,
    name: String,
}

/// A runnable as kept.
struct Kept {
    id: String,
    binding_id: String,
    name: Option<String>,
    command: Option<String>,
    /// Whether the person kept it, or changed it, rather than an agent.
    theirs: bool,
}

/// What to keep: a new one, or the one of this id said again.
pub struct Keep<'a> {
    pub project_id: &'a str,
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub command: Option<&'a str>,
    /// By its name or its slug; without one, the one it runs in already, or the project's only one.
    pub repository: Option<&'a str>,
    /// The task whose lead keeps it, which it goes with as that task's worktrees do; none kept by anyone else.
    pub task_id: Option<&'a str>,
}

/// How a repository runs, as an agent keeps it: its command, and what makes a fresh copy ready.
pub struct Way {
    pub command: String,
    pub setup: Option<String>,
}

fn refused(
    why: LaunchRefusedWhy,
    repository: Option<String>,
    repositories: Option<Vec<String>>,
) -> ErrorCode {
    ErrorCode::LaunchRefused {
        why,
        repository,
        repositories,
        task: None,
        runnable: None,
        worker: None,
        on: None,
        port: None,
    }
}

/// The project's repositories here, in the order they came.
fn bindings(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
) -> Result<Vec<Binding>, ActError> {
    writing.read(|connection| {
        let read = rows(
            connection,
            "SELECT b.id, b.slug, b.display_name FROM repository_bindings b
          JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
          WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
            (&instance.device_id, project_id),
            |row| {
                Ok(Binding {
                    id: row.get(0)?,
                    slug: row.get(1)?,
                    name: row.get(2)?,
                })
            },
        )?;
        Ok(read)
    })
}

/// The project's runnables, in its order.
fn kept(writing: &Writing<'_>, project_id: &str) -> Result<Vec<Kept>, ActError> {
    writing.read(|connection| {
        let read = rows(
            connection,
            "SELECT r.id, r.binding_id, r.name, r.command, a.kind IS 'person'
          FROM runnables r LEFT JOIN actors a ON a.id = r.kept_by_actor_id
          WHERE r.project_id = ?1 AND r.dropped_at IS NULL ORDER BY r.position, r.created_at, r.rowid",
            [project_id],
            |row| {
                Ok(Kept {
                    id: row.get(0)?,
                    binding_id: row.get(1)?,
                    name: row.get(2)?,
                    command: row.get(3)?,
                    theirs: row.get(4)?,
                })
            },
        )?;
        Ok(read)
    })
}

/// Records a fact of the project's, at its next revision, so every screen of it reads again.
pub(crate) fn record(
    writing: &Writing<'_>,
    project_id: &str,
    actor_id: &str,
    kind: &'static str,
    payload: Json,
) -> Result<(), ActError> {
    let before: Option<i64> = writing.read::<_, ActError>(|connection| {
        let sql = "SELECT revision FROM projects WHERE id = ?1";
        Ok(first(connection, sql, [project_id], |row| row.get(0))?)
    })?;
    let revision = writing.bump(Table::Projects, project_id, before.unwrap_or(1))?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: project_id,
        revision,
        kind,
        payload,
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

/// Words as they are kept; those with nothing in them are none.
fn trimmed(words: Option<&str>) -> Option<String> {
    let words = js::trim(words?);
    (!words.is_empty()).then(|| words.to_owned())
}

/// The one of these a repository is named by, by its name or its slug.
fn named<'a>(places: &'a [Binding], named: &str) -> Result<&'a Binding, ActError> {
    let wanted = js::trim(named).to_lowercase();
    let is_it = |one: &&Binding| one.name.to_lowercase() == wanted || one.slug == wanted;
    places.iter().find(is_it).ok_or_else(|| {
        let why = LaunchRefusedWhy::NoRepositoryNamed;
        refused(why, Some(named.to_owned()), Some(names_of(places))).into()
    })
}

fn names_of(places: &[Binding]) -> Vec<String> {
    places.iter().map(|one| one.name.clone()).collect()
}

/// Keeps how a repository runs, or, with none, goes back to working it out from what is in it. Gives its name.
pub fn keep_way(
    writing: &Writing<'_>,
    instance: &Instance,
    actor_id: &str,
    (project_id, repository): (&str, Option<&str>),
    way: Option<Way>,
) -> Result<String, ActError> {
    let places = bindings(writing, instance, project_id)?;
    let binding = match (repository, places.as_slice()) {
        (Some(repository), places) => named(places, repository)?,
        (None, [only]) => only,
        (None, []) => {
            return Err(ActError::Said {
                code: Box::new(refused(LaunchRefusedWhy::NoneToKeep, None, None)),
                words: format!(
                    "The project has no repository on {} to keep a way to run.",
                    this_device()
                ),
            });
        }
        (None, places) => {
            let why = LaunchRefusedWhy::WhichRepository;
            return Err(refused(why, None, Some(names_of(places))).into());
        }
    };
    let (command, setup) = way.map(|way| (way.command, way.setup)).unzip();
    let setup = setup.flatten();
    writing.run(
        sql!("UPDATE repository_bindings SET run_command = ?1, run_setup = ?2 WHERE id = ?3"),
        (&command, &setup, &binding.id),
    )?;
    let payload = fields! {
        "repository" => binding.name.as_str(),
        "command" => command,
        "setup" => setup,
    };
    let kind = "project.run_command_kept";
    record(writing, project_id, actor_id, kind, payload)?;
    Ok(binding.name.clone())
}

/// Which of the project's repositories here it runs in.
fn chosen<'a>(
    places: &'a [Binding],
    asked: &Keep<'_>,
    was: Option<&Kept>,
) -> Result<&'a Binding, ActError> {
    if let Some(repository) = asked.repository {
        return named(places, repository);
    }
    let found = match (was, places) {
        (Some(was), _) => places.iter().find(|one| one.id == was.binding_id),
        (None, [only]) => Some(only),
        (None, _) => None,
    };
    found.ok_or_else(|| match places {
        [] => ActError::Said {
            code: Box::new(refused(LaunchRefusedWhy::NoneToRunIn, None, None)),
            words: format!(
                "The project has no repository on {} to run it in.",
                this_device()
            ),
        },
        _ => refused(
            LaunchRefusedWhy::WhichRepositoryIn,
            None,
            Some(names_of(places)),
        )
        .into(),
    })
}

/// Keeps how the project runs: a new runnable at the end of its list, the one there is where the same is kept already, or
/// the one named said again. Gives its id.
pub fn keep(
    writing: &Writing<'_>,
    instance: &Instance,
    actor_id: &str,
    asked: &Keep<'_>,
) -> Result<String, ActError> {
    let (name, command) = (trimmed(asked.name), trimmed(asked.command));
    let project_id = asked.project_id;
    let kept = kept(writing, project_id)?;
    let was = match asked.id {
        None => None,
        Some(id) => Some(
            (kept.iter().find(|one| one.id == id))
                .ok_or_else(|| refused(LaunchRefusedWhy::RunnableGone, None, None))?,
        ),
    };
    let places = bindings(writing, instance, project_id)?;
    let binding = chosen(&places, asked, was)?;
    let Some(was) = was else {
        let same = (kept.iter()).find(|one| one.binding_id == binding.id && one.command == command);
        if let Some(same) = same {
            return Ok(same.id.clone());
        }
        let id = writing.id::<kinds::Runnable>()?;
        // At the end of the list: after every one, dropped or not, so positions never meet.
        let last: Option<i64> = writing.read::<_, ActError>(|connection| {
            let sql = "SELECT max(position) FROM runnables WHERE project_id = ?1";
            Ok(first(connection, sql, [project_id], |row| row.get(0))?.flatten())
        })?;
        writing.insert(&set!("runnables";
            "id" => id.clone(),
            "project_id" => project_id.to_owned(),
            "binding_id" => binding.id.clone(),
            "name" => name.clone(),
            "command" => command.clone(),
            "position" => last.unwrap_or(-1) + 1,
            "kept_by_actor_id" => actor_id.to_owned(),
            "created_at" => writing.timestamp()?,
            "task_id" => asked.task_id.map(str::to_owned),
        ))?;
        let payload = fields! {
            "name" => name,
            "command" => command,
            "repository" => binding.name.as_str(),
        };
        record(
            writing,
            project_id,
            actor_id,
            "project.runnable_kept",
            payload,
        )?;
        return Ok(id);
    };
    // One the person kept or changed stays theirs, whoever changes it after: no task's, so it never goes with one.
    writing.change(
        &was.id,
        &set!("runnables";
            "binding_id" => binding.id.clone(),
            "name" => name.clone(),
            "command" => command.clone(),
            "kept_by_actor_id" if (!was.theirs).then(|| actor_id.to_owned()),
            "task_id" => asked.task_id.filter(|_| !was.theirs).map(str::to_owned),
        ),
    )?;
    let payload = fields! {
        "id" => was.id.as_str(),
        "name" => name,
        "command" => command,
        "repository" => binding.name.as_str(),
    };
    record(
        writing,
        project_id,
        actor_id,
        "project.runnable_kept",
        payload,
    )?;
    Ok(was.id.clone())
}

/// Drops one of the project's runnables, its row kept; nothing where it isn't there.
pub fn drop(
    writing: &Writing<'_>,
    actor_id: &str,
    project_id: &str,
    id: &str,
) -> Result<(), ActError> {
    let kept = kept(writing, project_id)?;
    let Some(one) = kept.into_iter().find(|one| one.id == id) else {
        return Ok(());
    };
    writing.change(
        &one.id,
        &set!("runnables";
            "dropped_at" => writing.timestamp()?,
            "dropped_by_actor_id" => actor_id.to_owned(),
        ),
    )?;
    let payload = fields! {
        "id" => one.id,
        "name" => one.name,
        "command" => one.command,
    };
    record(
        writing,
        project_id,
        actor_id,
        "project.runnable_dropped",
        payload,
    )
}

/// Puts the project's runnables in the person's order: those named first, each once, then the others as they stood.
pub fn order(
    writing: &Writing<'_>,
    actor_id: &str,
    project_id: &str,
    ids: &[String],
) -> Result<(), ActError> {
    let kept = kept(writing, project_id)?;
    let named = (ids.iter()).flat_map(|id| kept.iter().filter(move |one| &one.id == id));
    let mut order: Vec<&str> = Vec::new();
    for one in named.chain(&kept) {
        if !order.contains(&one.id.as_str()) {
            order.push(&one.id);
        }
    }
    for (position, id) in (0i64..).zip(&order) {
        writing.run(
            sql!("UPDATE runnables SET position = ?1, revision = revision + 1 WHERE id = ?2"),
            (position, id),
        )?;
    }
    let ids = order.into_iter().map(Json::from).collect();
    let payload = fields! { "ids" => Json::List(ids) };
    record(
        writing,
        project_id,
        actor_id,
        "project.runnables_ordered",
        payload,
    )
}
