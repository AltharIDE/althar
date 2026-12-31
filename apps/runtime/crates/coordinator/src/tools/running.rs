//! The project run as Althar runs it for the person, by the coordinator or a lead (`run_project`, `stop_project`,
//! `set_run_command` and `keep_run`, packages/runtime/src/workspace/launches/launches.ts; ADR-023, ADR-097): one set of tools
//! for both. A lead runs its own worktree unless it names something else; the coordinator a fresh copy of the branch the
//! project works toward. Either may name a task's worktree, a branch or a pull request, which run in a copy Althar fetches
//! itself.

use std::time::Duration;

use althar_kit::errors::{ErrorCode, LaunchRefusedWhy};
use althar_kit::js;
use althar_record::rusqlite::Connection;
use althar_rt_place::launches::listed::{Runnable, Told};
use althar_rt_place::launches::{self, Ref, RefKind};
use althar_rt_place::runnables::{self, Keep, Way};
use althar_rt_place::scratch::{BuildsAs, builds_as};
use althar_rt_place::task_kinds::ASIDE_BUILDS;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::json::said;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, parent_of, text};

/// How long an agent waits for a run it started to say where it answers, so it can give the person a link, or read it.
const ANSWERING_WITHIN: Duration = Duration::from_secs(30);

fn refused<T>(words: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Refused(words.into()))
}

/// A word an input gives, trimmed: none where it gives none, or nothing in it.
fn filled<'a>(given: &'a Json, name: &str) -> Option<&'a str> {
    text(given, name)
        .map(js::trim)
        .filter(|word| !word.is_empty())
}

/// What the project runs, a line each, for an agent: by name, what it runs, and which is the default.
fn listed(all: &[Runnable]) -> String {
    if all.is_empty() {
        return "The project has nothing to run that Althar can tell.".to_owned();
    }
    let each = all.iter().map(|one| {
        let runs = match &one.name {
            Some(name) => format!("{name}: `{}`", one.command),
            None => one.command.clone(),
        };
        match one.own {
            true => format!("- {runs} ({}'s own way to run)", one.repository),
            false => format!("- {runs}"),
        }
    });
    let each: Vec<String> = each.collect();
    format!(
        "What the project runs, the first by default:\n{}",
        each.join("\n")
    )
}

/// Where a run is, in words, and what an agent is told to do once it answers, or where it ended at once.
struct Tells {
    place: String,
    answering: &'static str,
    quiet: &'static str,
}

const OWN: (&str, &str) = (
    "Read it there, or take a screenshot of it with screenshot; stop it with stop_project once you no longer need it.",
    "Fix what stopped it, or, if how it runs is wrong, keep how with set_run_command or keep_run, and run it again.",
);
const ANOTHER: (&str, &str) = (
    "Give the person that address as a link, with the page on it they'd want, if one; they can open and stop it from Run’s list too.",
    "Tell the person why, in a sentence; if how it runs is wrong, keep how with set_run_command or keep_run and run it again.",
);

/// How a run is once it says where it answers, or ends, or a while goes by; `run` is none where it is gone meanwhile.
fn went(command: &str, tells: &Tells, run: Option<&Told>) -> String {
    let Tells {
        place,
        answering,
        quiet,
    } = tells;
    if let Some(run) = run
        && let Some(how) = &run.ended
    {
        let ended = format!("`{command}` in {place} ended at once{how}");
        // Said as it is, so whoever reads it knows nothing was cut off.
        return match &run.last {
            None => format!("{ended}, and printed nothing, on stdout or stderr.\n\n{quiet}"),
            Some(last) => {
                format!("{ended}. Its last lines, stdout and stderr:\n\n{last}\n\n{quiet}")
            }
        };
    }
    match run.and_then(|run| run.url.as_ref()) {
        Some(url) => format!("Running `{command}` in {place}, at {url}. {answering}"),
        None => format!(
            "Running `{command}` in {place}. It hasn't said where it answers yet; the person sees it in Run’s list, with its address once it says, and stops it there."
        ),
    }
}

/// A task of the project named by a call, by its id or its slug.
struct Task {
    id: String,
    slug: String,
}

impl Planner {
    /// A run refused, in words for the agent, with what it can do about it; anything else as it failed.
    fn not_run(&self, error: ActError) -> Failure {
        let why = match &error {
            ActError::Refused(code) | ActError::Said { code, .. } => match **code {
                ErrorCode::LaunchRefused { why, .. } => Some(why),
                _ => None,
            },
            _ => None,
        };
        let Some(why) = why else {
            return self.failed(error);
        };
        let words = self.words_of(error);
        Failure::Refused(match why {
            LaunchRefusedWhy::NoWayToRun => {
                let asks = " Ask the coordinator to keep how it runs.";
                let words = words.strip_suffix(asks).unwrap_or(&words);
                format!(
                    "{words} Read the repository and keep how it runs with set_run_command, then run it again."
                )
            }
            _ => words,
        })
    }

    async fn runnables(&self, project_id: &str) -> Result<Vec<Runnable>, Failure> {
        let all = self.launches.runnables(project_id).await;
        all.map_err(|error| self.not_run(error))
    }

    async fn listed(&self, project_id: &str) -> Result<String, Failure> {
        Ok(listed(&self.runnables(project_id).await?))
    }

    /// The project's runnable an agent names, by its name or its command; its default without one.
    async fn named_run(
        &self,
        project_id: &str,
        run: Option<&str>,
    ) -> Result<Option<Runnable>, Failure> {
        let wanted = run.map(|run| js::trim(run).to_lowercase());
        let Some(wanted) = wanted.filter(|wanted| !wanted.is_empty()) else {
            return Ok(None);
        };
        let all = self.runnables(project_id).await?;
        let is_it = |one: &&Runnable| {
            let name = one.name.as_ref().map(|name| name.to_lowercase());
            name.as_ref() == Some(&wanted) || one.command.to_lowercase() == wanted
        };
        match all.iter().find(is_it) {
            Some(found) => Ok(Some(found.clone())),
            None => refused(format!(
                "The project runs nothing called {}. {}",
                run.unwrap_or_default(),
                listed(&all)
            )),
        }
    }

    async fn task_named(&self, project_id: &str, named: &str) -> Result<Option<Task>, Failure> {
        let (project_id, named) = (project_id.to_owned(), named.to_owned());
        let task = self.read(move |connection| {
            let task =
                "SELECT id, slug FROM tasks WHERE project_id = ?1 AND (id = ?2 OR slug = ?2)";
            first(connection, task, [&project_id, &named], |row| {
                Ok(Task {
                    id: row.get(0)?,
                    slug: row.get(1)?,
                })
            })
        });
        task.await
    }

    /// The branch the project works toward, where it says one (ADR-093).
    async fn works_toward(&self, project_id: &str) -> Result<Option<String>, Failure> {
        let project_id = project_id.to_owned();
        let toward = self.read(move |connection| {
            let toward = "SELECT work_toward FROM repository_bindings
              WHERE project_id = ?1 AND detached_at IS NULL AND work_toward IS NOT NULL ORDER BY created_at, rowid";
            first(connection, toward, [&project_id], |row| row.get(0))
        });
        toward.await
    }

    /// Whether a lead's own task is an aside that never installs, builds or runs.
    async fn never_builds(&self, access: &Access) -> Result<bool, Failure> {
        let Some(task_id) = parent_of(access).map(str::to_owned) else {
            return Ok(false);
        };
        let stands = move |connection: &Connection| builds_as(connection, &task_id);
        Ok(self.read(stands).await? == BuildsAs::Never)
    }

    /// Starts a run an agent asked for, and says how it is once it says where it answers, or ends, or a while goes by.
    async fn runs_for(
        &self,
        access: &Access,
        (task, given, wanted): (Option<Task>, &Json, Option<Ref>),
        (place, (answering, quiet)): (String, (&'static str, &'static str)),
    ) -> Result<Answer, Failure> {
        let project_id = &access.project_id;
        let named = self.named_run(project_id, text(given, "run")).await?;
        let asked = launches::Asked {
            project_id: project_id.clone(),
            task_id: task.map(|task| task.id),
            runnable_id: named.map(|one| one.id),
            repository: text(given, "repository").map(str::to_owned),
            thread_id: Some(access.thread_id.clone()),
            r#ref: wanted,
        };
        let started = Box::pin(self.launches.start(asked)).await;
        let started = started.map_err(|error| self.not_run(error))?;
        // It mostly says where it answers within seconds: waiting for that gives the person a link at once.
        let clock = self.background.clock();
        let settled = self.launches.settled(clock, &started.id, ANSWERING_WITHIN);
        let run = settled.await;
        // A branch's run says what Althar fetched of it.
        let place = match &started.branch {
            None => place,
            Some(branch) => {
                let commit = run.as_ref().and_then(|run| run.commit.as_deref());
                let commit = commit.map(|commit| format!(" at {}", js::slice_to(commit, 12)));
                format!(
                    "a copy of {branch}{}, fetched just now",
                    commit.unwrap_or_default()
                )
            }
        };
        let tells = Tells {
            place,
            answering,
            quiet,
        };
        Ok(Answer::Text(went(&started.command, &tells, run.as_ref())))
    }
}

/// `run_project`.
pub(super) async fn run_project(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let access = &call.access;
    // An aside that never builds runs nothing, its own copy, a task's worktree or a branch's: each is set up to run.
    if planner.never_builds(access).await? {
        return refused(ASIDE_BUILDS);
    }
    let asked = ["task", "branch", "pull_request"].map(|name| given.field(name));
    if asked.iter().flatten().count() > 1 {
        return refused("Give one of task, branch or pull_request.");
    }
    let [named, branch, pull_request] = asked.map(|one| one.map(said));
    let of = |kind| move |which| Ref { kind, which };
    let wanted = branch.map(of(RefKind::Branch));
    let wanted = wanted.or_else(|| pull_request.map(of(RefKind::PullRequest)));
    // A lead naming nothing runs its own worktree.
    let own = parent_of(access).filter(|_| named.is_none() && wanted.is_none());
    let task = match own.or(named.as_deref()) {
        None => None,
        Some(reference) => {
            let found = planner.task_named(&access.project_id, reference).await?;
            if found.is_none() {
                return refused(match own {
                    None => format!("This project has no task {reference}. list_tasks shows them."),
                    Some(_) => "Althar can’t find this task. Tell the person.".to_owned(),
                });
            }
            found
        }
    };
    let tells = match (&task, own) {
        (Some(_), Some(_)) => ("your worktree".to_owned(), OWN),
        (Some(task), None) => (format!("{}'s worktree", task.slug), ANOTHER),
        (None, _) => {
            let toward = planner.works_toward(&access.project_id).await?;
            let toward = toward.unwrap_or_else(|| "the default branch".to_owned());
            (format!("a fresh copy of {toward}"), ANOTHER)
        }
    };
    planner
        .runs_for(access, (task, &given, wanted), tells)
        .await
}

/// `stop_project`.
pub(super) async fn stop_project(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let access = &call.access;
    let is_lead = access.role == Role::Lead;
    let (task_id, place) = match text(&given, "task") {
        Some(named) => match planner.task_named(&access.project_id, named).await? {
            Some(task) => (Some(task.id), format!("{}'s worktree", task.slug)),
            None => {
                return refused(format!(
                    "This project has no task {named}. list_tasks shows them."
                ));
            }
        },
        None if is_lead => (access.task_id.clone(), "your worktree".to_owned()),
        None => (None, "your copies".to_owned()),
    };
    let launches = &planner.launches;
    let ours = launches.in_place(&access.project_id, task_id.as_deref());
    let wanted = filled(&given, "run").map(str::to_lowercase);
    let is_it = |one: &&Told| {
        wanted.as_ref().is_none_or(|wanted| {
            let name = one.name.as_ref().map(|name| name.to_lowercase());
            name.as_ref() == Some(wanted) || one.command.to_lowercase() == *wanted
        })
    };
    let chosen: Vec<&Told> = ours.iter().filter(is_it).collect();
    if chosen.is_empty() {
        if ours.is_empty() {
            return Ok(Answer::Text(format!(
                "Nothing runs in {place}, so there was nothing to stop."
            )));
        }
        let there = ours
            .iter()
            .map(|one| one.name.as_ref().unwrap_or(&one.command));
        let there: Vec<&str> = there.map(String::as_str).collect();
        return refused(format!(
            "Nothing called {} runs in {place}. What runs there: {}.",
            text(&given, "run").unwrap_or_default(),
            there.join(", ")
        ));
    }
    for one in &chosen {
        launches.stop(&one.id).await;
    }
    let stopped: Vec<String> = (chosen.iter())
        .map(|one| format!("`{}`", one.command))
        .collect();
    Ok(Answer::Text(format!(
        "Stopped {} in {place}.",
        stopped.join(", ")
    )))
}

/// `set_run_command`.
pub(super) async fn set_run_command(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let command = filled(&given, "command").map(str::to_owned);
    let setup = filled(&given, "setup").map(str::to_owned);
    let way = command.clone().map(|command| Way {
        command,
        setup: setup.clone(),
    });
    let repository = text(&given, "repository").map(str::to_owned);
    let (instance, by) = (
        planner.parts.instance.clone(),
        planner.actor_of(&call.access),
    );
    let project_id = call.access.project_id;
    let kept = planner.parts.ledger.write(None, move |writing| {
        let of = (project_id.as_str(), repository.as_deref());
        runnables::keep_way(writing, &instance, &by, of, way)
    });
    let repository = kept.await.map_err(|error| planner.not_run(error))?;
    Ok(Answer::Text(match command {
        None => format!("Althar works out how {repository} runs from the repository again."),
        Some(command) => {
            let after = setup.map(|setup| {
                format!(", after `{setup}`, which sets up each new task's worktree too")
            });
            format!(
                "Kept: {repository} runs with `{command}`{}.",
                after.unwrap_or_default()
            )
        }
    }))
}

/// `keep_run`.
pub(super) async fn keep_run(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let access = &call.access;
    let project_id = &access.project_id;
    let Some(name) = filled(&given, "name").map(str::to_owned) else {
        return refused("Give it a name, such as Storybook.");
    };
    let all = planner.runnables(project_id).await?;
    let lower = name.to_lowercase();
    let same = all.into_iter().find(|one| {
        let kept = one.name.as_ref().map(|name| name.to_lowercase());
        kept.as_ref() == Some(&lower)
    });
    let (project, by) = (project_id.clone(), planner.actor_of(access));
    let Some(command) = filled(&given, "command").map(str::to_owned) else {
        let Some(same) = same else {
            return refused(format!("The project runs nothing called {name}."));
        };
        let dropped = planner.parts.ledger.write(None, move |writing| {
            runnables::drop(writing, &by, &project, &same.id)
        });
        dropped.await.map_err(|error| planner.not_run(error))?;
        let left = planner.listed(project_id).await?;
        return Ok(Answer::Text(format!("Dropped {name}. {left}")));
    };
    let repository = text(&given, "repository").map(str::to_owned);
    // A lead's is its task's: it goes as that task's worktree does.
    let task_id = parent_of(access).map(str::to_owned);
    let instance = planner.parts.instance.clone();
    let (called, runs) = (name.clone(), command.clone());
    let kept = planner.parts.ledger.write(None, move |writing| {
        let keep = Keep {
            project_id: &project,
            id: same.as_ref().map(|one| one.id.as_str()),
            name: Some(&called),
            command: Some(&runs),
            repository: repository.as_deref(),
            task_id: task_id.as_deref(),
        };
        runnables::keep(writing, &instance, &by, &keep)
    });
    kept.await.map_err(|error| planner.not_run(error))?;
    let all = planner.listed(project_id).await?;
    Ok(Answer::Text(format!(
        "Kept: {name} runs with `{command}`. {all}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told() -> Told {
        Told {
            id: "proc_1".to_owned(),
            name: None,
            command: "bun run dev".to_owned(),
            url: None,
            commit: None,
            ended: None,
            last: None,
        }
    }

    fn says(run: Option<&Told>) -> String {
        let (answering, quiet) = ("Read it.", "Mend it.");
        let place = "your worktree".to_owned();
        let tells = Tells {
            place,
            answering,
            quiet,
        };
        went("bun run dev", &tells, run)
    }

    #[test]
    fn a_run_says_how_it_went() {
        let answers = Told {
            url: Some("http://localhost:5173".to_owned()),
            ..told()
        };
        assert_eq!(
            says(Some(&answers)),
            "Running `bun run dev` in your worktree, at http://localhost:5173. Read it."
        );
        let quiet = says(Some(&told()));
        assert_eq!(quiet, says(None));
        assert!(quiet.contains("It hasn't said where it answers yet"));
        let ended = |last: Option<&str>| Told {
            ended: Some(", with exit code 1".to_owned()),
            last: last.map(str::to_owned),
            ..answers.clone()
        };
        assert_eq!(
            says(Some(&ended(None))),
            "`bun run dev` in your worktree ended at once, with exit code 1, and printed nothing, on stdout or stderr.\n\nMend it."
        );
        assert_eq!(
            says(Some(&ended(Some("no such script")))),
            "`bun run dev` in your worktree ended at once, with exit code 1. Its last lines, stdout and stderr:\n\nno such script\n\nMend it."
        );
    }

    #[test]
    fn what_the_project_runs_is_a_line_each() {
        assert_eq!(
            listed(&[]),
            "The project has nothing to run that Althar can tell."
        );
        let one = |name: Option<&str>, own| Runnable {
            id: String::new(),
            name: name.map(str::to_owned),
            command: "make".to_owned(),
            repository: "ledger".to_owned(),
            own,
        };
        assert_eq!(
            listed(&[one(None, true), one(Some("Docs"), false)]),
            "What the project runs, the first by default:\n- make (ledger's own way to run)\n- Docs: `make`"
        );
    }
}
