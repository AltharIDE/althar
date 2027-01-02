//! "Run it" of a pull request under review (`runIt`, packages/runtime/src/workflow/reviews/reviews.ts): how far its code is
//! trusted, as the person says or their setting answers. Safely, its packages are installed with their install scripts off;
//! fully, or the team's own, it is set up as the team's code is. Its lead starts afresh to run it, told so.

use std::path::PathBuf;

use althar_domain::AggregateType;
use althar_kit::errors::ReviewRefusedWhy as Why;
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Envelope, Fact, fields, set};
use althar_rt_place::reviewing::{Reviewed, Trust, review_in, review_of};
use althar_rt_place::settings::switches;
use althar_rt_place::setups::{Installed, Setups};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use althar_wire::generated::AppSettingsRunOutside as RunOutside;

use super::{Inner, Refusal, Reviews};

/// How many of a lockfile's packages that didn't install Run safely names, the rest counted.
const MISSING_NAMED: usize = 8;

/// How pressing Run it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunIt {
    /// It comes from outside the project, and neither the person nor their setting says how far to trust it.
    Asks,
    /// It runs, and how far it is trusted.
    Ran { trust: Trust, said: String },
}

/// Who says how far a pull request's code is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trusting {
    /// It comes from outside the project: the person says, or their setting. Else it is the team's own.
    pub outside: bool,
    /// What their setting answers for code from outside; none where it asks each time.
    pub setting: Option<Trust>,
}

fn setting(connection: &Connection) -> Result<Option<Trust>, ReadError> {
    Ok(match switches(connection)?.run_outside {
        RunOutside::Ask => None,
        RunOutside::Safe => Some(Trust::Safe),
        RunOutside::Full => Some(Trust::Full),
    })
}

/// The task's copy of the pull request, here.
struct Copy {
    folder_id: String,
    project_id: String,
    path: PathBuf,
    trust: Option<Trust>,
    thread_id: String,
    /// The pull request it is a copy of, where it isn't the task's own.
    reviewing: Option<String>,
}

fn copy_of(
    connection: &Connection,
    task_id: &str,
    device_id: &str,
) -> Result<Option<Copy>, ReadError> {
    first(
        connection,
        "SELECT w.id, w.project_id, w.path, w.trust, t.id, w.reviewing FROM folders w
          JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
          WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'read' AND w.state = 'ready' ORDER BY w.created_at LIMIT 1",
        [task_id, device_id],
        |row| {
            Ok(Copy {
                folder_id: row.get(0)?,
                project_id: row.get(1)?,
                path: PathBuf::from(row.get::<_, String>(2)?),
                trust: row.get::<_, Option<String>>(3)?.and_then(|kept| Trust::of(&kept)),
                thread_id: row.get(4)?,
                reviewing: row.get(5)?,
            })
        },
    )
}

/// What it does, and the line of its thread that says so: what an install printed is its lead's to read, folded under the
/// line, never in it.
struct Said {
    said: String,
    title: String,
    description: Option<String>,
    details: Option<String>,
}

impl Said {
    fn plain(said: String) -> Self {
        let (title, rest) = match said.split_once('\n') {
            Some((title, rest)) => (title.to_owned(), Some(rest.replace('\n', " "))),
            None => (said.clone(), None),
        };
        Self {
            said,
            title,
            description: rest,
            details: None,
        }
    }

    /// How a safe install went, its lockfile's packages from a git host or a tarball that didn't install each by name.
    fn safely(name: &str, installed: &Installed) -> Self {
        let Some(command) = installed.command else {
            return Self::plain(format!(
                "Runs {name} safely: it has no lockfile Althar knows, so nothing was installed. Its commands run offline in the sandbox."
            ));
        };
        let missed = missed(installed);
        if installed.ok {
            return Self::plain(format!(
                "Runs {name} safely: installed with `{command}`, install scripts off, from the registries its base branch names. Its commands run offline in the sandbox.{missed}"
            ));
        }
        let printed = &installed.printed;
        let title = format!(
            "Runs {name} safely, but not everything installed with its install scripts off."
        );
        let fully = "Trust fully runs them as the team's code does.";
        let shown = Some(printed.as_str()).filter(|printed| !printed.is_empty());
        let shown = shown.map(|printed| format!("\n{printed}"));
        Self {
            said: format!(
                "Runs {name} safely, but not everything installed with its install scripts off (`{command}`):\n{printed}{missed}\n{fully}"
            ),
            title,
            description: Some(trim(&format!("{} {fully}", trim(&missed))).to_owned()),
            details: Some(format!("$ {command}{}", shown.unwrap_or_default())),
        }
    }

    fn trusted(name: &str, review: &Reviewed) -> Self {
        Self::plain(match review.outside {
            true => format!(
                "Trusts {name} fully: it is set up and runs as the team's code does, with its install scripts and the network."
            ),
            false => format!(
                "Runs {name}, the team's own: it is set up and runs as the team's code does."
            ),
        })
    }
}

fn missed(installed: &Installed) -> String {
    let missing = &installed.missing;
    if missing.is_empty() {
        return String::new();
    }
    let named = missing.iter().take(MISSING_NAMED);
    let named: Vec<String> = named
        .map(|one| format!("{} ({})", one.name, one.from))
        .collect();
    let more = match missing.len().saturating_sub(MISSING_NAMED) {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    format!(
        "\nNot installed, as they come from outside its registries: {}{more}. Trust fully installs them.",
        named.join(", ")
    )
}

impl Reviews {
    /// Runs a reviewed pull request's code as far as it is trusted: `how`, where the person says, else as their setting for
    /// code from outside the project answers; the team's own at once. Pressed twice, it is installed once.
    pub async fn run_it(
        &self,
        setups: &Setups,
        by: Option<Cause>,
        (task_id, how): (&str, Option<Trust>),
    ) -> Result<RunIt, ActError> {
        let runs = Box::pin(self.0.run_it(setups, by, (task_id, how)));
        self.0.one_at_a_time.with_lock(task_id, runs).await
    }

    /// Who says how far the code a task reviews is trusted; none for a task that reviews none.
    pub async fn trusting(&self, task_id: &str) -> Result<Option<Trusting>, ActError> {
        let (task, device_id) = (task_id.to_owned(), self.0.instance.device_id.clone());
        let read = self.0.reads.run(Lane::Interactive, move |connection| {
            let found = found(connection, &task, &device_id)?;
            let setting = setting(connection)?;
            Ok::<_, ReadError>(found.map(|(review, _)| Trusting {
                outside: review.outside,
                setting,
            }))
        });
        Ok(read.await?)
    }
}

/// The pull request a task's copy here is of, with that copy; the task's own review where it has none here.
fn found(
    connection: &Connection,
    task_id: &str,
    device_id: &str,
) -> Result<Option<(Reviewed, Option<Copy>)>, ReadError> {
    let copy = copy_of(connection, task_id, device_id)?;
    let of = copy.as_ref().and_then(|copy| copy.reviewing.as_deref());
    // What the copy is of, never another pull request the task reviews: how far this code is trusted goes by who wrote it.
    let review = match of {
        Some(url) => review_in(connection, task_id, Some(url))?,
        None => review_of(connection, task_id)?,
    };
    Ok(review.map(|review| (review.reviewed, copy)))
}

impl Inner {
    async fn run_it(
        &self,
        setups: &Setups,
        by: Option<Cause>,
        (task_id, how): (&str, Option<Trust>),
    ) -> Result<RunIt, ActError> {
        let (task, device_id) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let found = found(connection, &task, &device_id)?;
            Ok::<_, ReadError>((found, setting(connection)?))
        });
        let (found, setting) = read.await?;
        let Some((review, copy)) = found else {
            return Err(Refusal::of(Why::NothingToRun).into());
        };
        let Some(copy) = copy else {
            return Err(Refusal::of(Why::CopyElsewhere).into());
        };
        let asked = match review.outside {
            true => how.or(setting),
            false => Some(Trust::Full),
        };
        let Some(asked) = asked else {
            return Ok(RunIt::Asks);
        };
        let words = &review.words;
        let name = format!("{} {}{}", words.short, words.prefix, review.number);
        if let Some(had) = copy
            .trust
            .filter(|had| *had == asked || *had == Trust::Full)
        {
            let so = match had {
                Trust::Full => "as trusted",
                Trust::Safe => "safely",
            };
            return Ok(RunIt::Ran {
                trust: had,
                said: format!("{name} runs {so} already."),
            });
        }
        let said = match asked {
            Trust::Full => Said::trusted(&name, &review),
            Trust::Safe => {
                let of = (copy.project_id.as_str(), copy.path.as_path());
                let installed = setups.install_safely(&self.git, of, &review.base_commit);
                // As Althar stops, it is left as it was, for the person to press again.
                let Some(installed) = installed.await? else {
                    let stopped = ReadError::unreadable("the install", "Althar is closing");
                    return Err(ActError::Read(stopped));
                };
                Said::safely(&name, &installed)
            }
        };
        let actor_id = match &by {
            Some(by) => by.actor_id.clone(),
            None => self.instance.person_id.clone(),
        };
        self.trusts(by, &copy, asked, &said).await?;
        // Its lead starts afresh to run it, in the role its trust gives it, told so.
        self.sessions.moved(&copy.thread_id, None);
        let body = format!(
            "{} Run what shows whether it works: its tests, and where it has one, its app.",
            said.said
        );
        if let Err(error) = self.tells(&copy.thread_id, &body, &actor_id).await {
            tracing::warn!(%error, "Could not tell a review’s lead to run it");
        }
        let task = task_id.to_owned();
        let touched = (self.ledger).write(None, move |writing| touch_card(writing, &task));
        touched.await?;
        Ok(RunIt::Ran {
            trust: asked,
            said: said.said,
        })
    }

    /// Keeps how far a copy's code is trusted, and says so in its thread: refused where the copy went meanwhile.
    async fn trusts(
        &self,
        by: Option<Cause>,
        copy: &Copy,
        trust: Trust,
        said: &Said,
    ) -> Result<(), ActError> {
        let (folder, project) = (copy.folder_id.clone(), copy.project_id.clone());
        let (thread, system) = (copy.thread_id.clone(), self.instance.system_id.clone());
        let notice = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => said.title.clone(),
            "description" if said.description.clone(),
            "details" if said.details.clone(),
        );
        let write = move |writing: &althar_record::Writing<'_>| {
            let there = "SELECT 1 FROM folders WHERE id = ?1 AND state = 'ready'";
            let there = writing.read(|connection| {
                first(connection, there, [&folder], |_| Ok(())).map_err(ActError::from)
            })?;
            if there.is_none() {
                return Err(ActError::from(Refusal::of(Why::CopyElsewhere)));
            }
            let trusted = set!("folders"; "trust" => trust.as_str().to_owned());
            let revision = writing.change(&folder, &trusted)?;
            writing.record(&Fact {
                project_id: Some(&project),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &folder,
                revision,
                kind: "folder.trusted",
                payload: fields! { "trust" => trust.as_str() },
                actor_id: &system,
                command_id: None,
            })?;
            add_item(writing, &At::of(&project, &thread), &notice)?;
            Ok(())
        };
        self.ledger.write(by, write).await
    }

    /// Tells a task's lead something of Althar's, as a quiet message: whose command it came with is kept, its words are
    /// Althar's.
    pub(super) async fn tells(
        &self,
        thread_id: &str,
        body: &str,
        actor_id: &str,
    ) -> Result<(), ActError> {
        let id = self.ledger.making().id_as("cmd");
        let envelope = Envelope {
            command_id: id.map_err(ActError::from)?,
            command_type: "thread.send",
            actor_id: actor_id.to_owned(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: Json::Fields(vec![("threadId".to_owned(), thread_id.into())]),
        };
        let message = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, body)
        };
        self.sessions.send(message).await.map(drop)
    }
}
