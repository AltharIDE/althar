//! What a round of a lead resolving a conflict writes down, each step with its fact and what its thread says of it
//! (`beginRound`, `reviseRound`, `endRound`, packages/runtime/src/workflow/conflicts/changeConflicts.ts).

use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::{Fact, Set, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};

use super::rounds::Round;
use super::words::{Conflict, checks_failed, where_line};

/// A task whose lead a round is asked of.
#[derive(Clone, Debug)]
pub struct Task {
    pub project_id: String,
    pub task_id: String,
    pub thread_id: String,
}

/// What a round asks its lead once it has a place, where it had none.
#[derive(Clone, Debug, PartialEq)]
pub struct Waited {
    pub attempt: i64,
    pub body: String,
    /// What its asking is said to be for, beside who asks.
    pub why: Json,
    pub since: String,
}

impl Waited {
    fn json(&self) -> Json {
        fields! {
            "attempt" => self.attempt,
            "body" => self.body.as_str(),
            "why" => self.why.clone(),
            "since" => self.since.as_str(),
        }
    }

    pub fn read(kept: &str) -> Option<Self> {
        let kept = Json::parse(kept).ok()?;
        let Some(Json::Number(attempt)) = kept.get("attempt") else {
            return None;
        };
        Some(Self {
            attempt: *attempt as i64,
            body: kept.text_of("body")?.to_owned(),
            why: kept
                .get("why")
                .filter(|why| why.fields().is_some())?
                .clone(),
            since: kept.text_of("since")?.to_owned(),
        })
    }
}

/// Where the task's branches were when a round ended, by repository.
pub type Ended = Vec<(String, String)>;

fn ended_json(ended: &Ended) -> Json {
    let one = |(repository, head): &(String, String)| fields! { "repository" => repository.as_str(), "head" => head.as_str() };
    Json::List(ended.iter().map(one).collect())
}

/// What a thread says of a round.
#[derive(Clone, Debug)]
pub struct Notice {
    warns: bool,
    title: String,
    description: Option<String>,
}

impl Notice {
    pub fn info(title: impl Into<String>) -> Self {
        Self {
            warns: false,
            title: title.into(),
            description: None,
        }
    }

    pub fn warning(title: impl Into<String>) -> Self {
        Self {
            warns: true,
            ..Self::info(title)
        }
    }

    pub fn saying(self, description: impl Into<String>) -> Self {
        Self {
            description: Some(description.into()),
            ..self
        }
    }
}

/// Says something of a round on its task's thread.
pub fn say(
    writing: &Writing<'_>,
    (project_id, thread_id): (&str, &str),
    notice: Notice,
) -> Result<(), ActError> {
    let severity = if notice.warns { "warning" } else { "info" };
    let said = content!(Notice;
        "source" => "runtime",
        "severity" => severity,
        "title" => notice.title,
        "description" if notice.description,
    );
    add_item(writing, &At::of(project_id, thread_id), &said)?;
    Ok(())
}

/// A conflict its lead is to resolve.
#[derive(Clone, Debug)]
pub struct Beginning<'a> {
    pub task: &'a Task,
    /// The pull request it is on, and as its lines name it; none for one merging here.
    pub url: Option<&'a str>,
    pub place: Option<&'a str>,
    pub conflicts: &'a [Conflict],
    /// The checks that had failed there too, for its lead to fix in the same go.
    pub failing: Option<&'a [String]>,
    pub body: &'a str,
}

/// Records a round and says it in the thread; its id. Without a place among the agents at work (`placed`), it keeps its ask,
/// and waits.
pub fn begin(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Beginning<'_>,
    placed: bool,
) -> Result<String, ActError> {
    let Beginning { task, url, .. } = *round;
    let (id, at) = (
        writing.id::<kinds::ConflictResolution>()?,
        writing.timestamp()?,
    );
    let waits = (!placed).then(|| Waited {
        attempt: 1,
        body: round.body.to_owned(),
        why: fields! {},
        since: at.clone(),
    });
    let conflicts = Json::List(round.conflicts.iter().map(Conflict::json).collect());
    writing.insert(&set!("conflict_resolutions";
        "id" => id.clone(),
        "project_id" => task.project_id.clone(),
        "task_id" => task.task_id.clone(),
        "pull_request_url" => url.map(str::to_owned),
        "conflicts" => conflicts.text(),
        "attempt" => 1_i64,
        "state" => "resolving".to_owned(),
        "waiting" => waits.as_ref().map(|waits| waits.json().text()),
        "created_at" => at.clone(),
        "updated_at" => at,
    ))?;
    let what = round.conflicts.iter().map(|one| {
        fields! {
            "repository" => one.repository.as_str(),
            "branch" => one.branch.as_str(),
            "files" => one.files.clone(),
        }
    });
    let payload = fields! {
        "url" => url,
        "conflicts" => Json::List(what.collect()),
        "failing" if round.failing.map(<[String]>::to_vec),
        "waiting" if waits.is_some().then_some(true),
    };
    writing.record(&Fact {
        project_id: Some(&task.project_id),
        aggregate_type: AggregateType::ConflictResolution,
        aggregate_id: &id,
        revision: 1,
        kind: "conflict_resolution.started",
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    let whose = round.place.unwrap_or("It");
    let on = where_line(round.conflicts);
    let title = match round.failing {
        Some(failing) => format!(
            "{whose} conflicts with {on}, and {}.",
            checks_failed(failing)
        ),
        None => format!("{whose} conflicts with {on}."),
    };
    let does = match (round.failing.is_some(), placed) {
        (false, true) => "The lead is resolving it.",
        (false, false) => "The lead resolves it once an agent is free.",
        (true, true) => "The lead is resolving both.",
        (true, false) => "The lead resolves both once an agent is free.",
    };
    let thread = (task.project_id.as_str(), task.thread_id.as_str());
    say(writing, thread, Notice::info(title).saying(does))?;
    touch_card(writing, &task.task_id)?;
    Ok(id)
}

/// Changes a round, with what it says of it, and its task's card.
pub fn revise(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    kind: &'static str,
    set: Set,
    payload: Json,
) -> Result<(), ActError> {
    let set = set.with("updated_at", writing.timestamp()?);
    let revision = writing.change(&round.id, &set)?;
    writing.record(&Fact {
        project_id: Some(&round.project_id),
        aggregate_type: AggregateType::ConflictResolution,
        aggregate_id: &round.id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    touch_card(writing, &round.task_id)
}

/// Its lead was asked, by the message `asked` on its thread, which the round keeps; its fact says what asked it.
pub fn asked(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    (attempt, sequence): (i64, i64),
    said: Json,
) -> Result<(), ActError> {
    let set = set!("conflict_resolutions";
        "attempt" => attempt, "asked_sequence" => sequence, "waiting" => None::<String>);
    let kind = "conflict_resolution.asked";
    revise(writing, system_id, round, kind, set, said)
}

/// An earlier launch left it with its lead at work: it is asked again once it has a place.
pub fn waits_again(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    body: String,
) -> Result<(), ActError> {
    let waits = Waited {
        attempt: round.attempt,
        body,
        why: fields! { "restarted" => true },
        since: writing.timestamp()?,
    };
    let set = set!("conflict_resolutions"; "waiting" => waits.json().text());
    let kind = "conflict_resolution.waiting";
    revise(
        writing,
        system_id,
        round,
        kind,
        set,
        fields! { "restarted" => true },
    )?;
    let on = where_line(&round.on()?);
    let title = format!("Althar quit while the lead was resolving the conflict with {on}.");
    let notice = Notice::info(title).saying("The lead resumes once an agent is free.");
    say(writing, round.thread(), notice)
}

/// The checks failed on what Althar pushed for it: its lead fixes them, now it has a place, or once it does.
pub fn checks_fail(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    (failing, body): (&[String], &str),
    (title, placed): (String, bool),
) -> Result<(), ActError> {
    let why = fields! { "failing" => failing.to_vec() };
    let mut set = set!("conflict_resolutions"; "state" => "resolving".to_owned());
    if !placed {
        let waits = Waited {
            attempt: round.attempt + 1,
            body: body.to_owned(),
            why: why.clone(),
            since: writing.timestamp()?,
        };
        set = set.with("waiting", waits.json().text());
    }
    let kind = "conflict_resolution.checks_failed";
    revise(writing, system_id, round, kind, set, why)?;
    let does = match placed {
        true => "The lead is fixing them.",
        false => "The lead fixes them once an agent is free.",
    };
    say(writing, round.thread(), Notice::info(title).saying(does))
}

/// What Althar pushed for it went up, as `head`: it waits for the checks there.
pub fn pushed(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    (head, ended): (&str, &Ended),
    title: String,
) -> Result<(), ActError> {
    let set = set!("conflict_resolutions";
        "state" => "checking".to_owned(), "pushed_head" => head.to_owned(), "ended" => ended_json(ended).text());
    let kind = "conflict_resolution.pushed";
    let payload = fields! { "head" => head };
    revise(writing, system_id, round, kind, set, payload)?;
    say(writing, round.thread(), Notice::info(title))
}

/// It is over: resolved, with where its branches are, and what the thread says of it.
pub fn end(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    ended: Option<&Ended>,
    (notice, payload): (Option<Notice>, Json),
) -> Result<(), ActError> {
    let mut set = set!("conflict_resolutions";
        "state" => "resolved".to_owned(), "settled_at" => writing.timestamp()?);
    if let Some(ended) = ended {
        set = set.with("ended", ended_json(ended).text());
    }
    let kind = "conflict_resolution.resolved";
    revise(writing, system_id, round, kind, set, payload)?;
    match notice {
        Some(notice) => say(writing, round.thread(), notice),
        None => Ok(()),
    }
}

/// Its lead couldn't see it through: it is the person's, for `failure`.
pub fn fail(
    writing: &Writing<'_>,
    system_id: &str,
    round: &Round,
    (failure, ended): (&str, &Ended),
    notice: Notice,
) -> Result<(), ActError> {
    let set = set!("conflict_resolutions";
        "state" => "failed".to_owned(),
        "failure" => failure.to_owned(),
        "ended" => ended_json(ended).text(),
        "settled_at" => writing.timestamp()?);
    let kind = "conflict_resolution.failed";
    let payload = fields! { "failure" => failure };
    revise(writing, system_id, round, kind, set, payload)?;
    say(writing, round.thread(), notice)
}
