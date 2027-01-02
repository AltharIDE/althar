//! A project's automations, as its agents propose, change, pause and ask for them (packages/runtime/src/coordinator/tools/
//! automationTools.ts; docs/plans/automations.md); `list_automations` only reads the record. None turns itself on, nor does an
//! agent turn one on: that is the person's, from its card, whatever they said in the turn.

use althar_kit::js;
use althar_kit::time::local_zone;
use althar_record::Writing;
use althar_record::json::Json as Kept;
use althar_rt_read::automations::is_schedule;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workflow::automations::{self, Asked as Ask, By, Definition, Seen};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use serde_json::{Value, json};

use super::acting::line;
use super::planner::{Planner, Planning, text};
use super::settings::kept;
use super::words::persons_words;
use crate::moving::quoted;
use crate::picks::{Asked, Pick};

const DAY_NAMES: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

const NAME_LENGTH: usize = 60;

/// How long a run may work, in minutes: where nothing says, and from the least to the most.
const MINUTES: i64 = 45;
const MINUTES_BETWEEN: std::ops::RangeInclusive<f64> = 5.0..=240.0;

const SAY_WHEN: &str = r#"Say when as days and a time, such as days ["monday", "friday"] and at "09:00" (leave days out for every day), as every_hour_at, the minutes past the hour, or as on, an event (on issueLabeled with its label), narrowed with only by what that event has."#;

fn refused(words: impl Into<String>) -> Failure {
    Failure::Refused(words.into())
}

/// As the wire has it.
fn wire(kept: &Kept) -> Value {
    serde_json::from_str(&kept.text()).unwrap_or_default()
}

/// When it runs, from what the agent says: days at a time, every hour at a minute past, or an event.
fn schedule_of(when: &Json) -> Result<Value, Failure> {
    let given = |name: &str| when.field(name).map(|value| wire(&kept(value)));
    let schedule = if let Some(on) = given("on") {
        let is_labelled = on == "issueLabeled";
        let mut schedule = json!({ "every": on });
        if is_labelled {
            schedule["label"] = given("label").unwrap_or_else(|| json!(""));
            if let Some(how) = given("label_match") {
                schedule["match"] = how;
            }
        }
        let only = given("only").filter(|only| only.as_array().is_none_or(|all| !all.is_empty()));
        if let Some(only) = only {
            schedule["only"] = only;
        }
        schedule
    } else if let Some(minute) = given("every_hour_at") {
        json!({ "every": "hour", "minute": minute })
    } else {
        let named = when.field("days").and_then(Json::array);
        let days: Vec<usize> = match named {
            None => (1..=DAY_NAMES.len()).collect(),
            Some(named) => (named.iter().filter_map(Json::text))
                .filter_map(|named| DAY_NAMES.iter().position(|day| *day == named))
                .map(|day| day + 1)
                .collect(),
        };
        let at = text(when, "at").unwrap_or_default();
        // One digit, as people write it: 9:00.
        let mut starts = at.bytes();
        let is_short =
            starts.next().is_some_and(|one| one.is_ascii_digit()) && starts.next() == Some(b':');
        let zero = if is_short { "0" } else { "" };
        json!({ "every": "week", "days": days, "at": format!("{zero}{at}") })
    };
    if is_schedule(&schedule) {
        Ok(schedule)
    } else {
        Err(refused(SAY_WHEN))
    }
}

fn name_of(given: &str) -> Result<&str, Failure> {
    let name = js::trim(given);
    if name.is_empty() || js::length(name) > NAME_LENGTH {
        return Err(refused(
            "Give it a name of a few words, at most 60 characters: “Morning review”.",
        ));
    }
    Ok(name)
}

fn minutes_of(given: &Json) -> Result<i64, Failure> {
    match given {
        Json::Number(minutes) if MINUTES_BETWEEN.contains(minutes) => Ok(*minutes as i64),
        _ => Err(refused("minutes is between 5 and 240.")),
    }
}

/// What a review of its own is asked for: only pull requests asking for the person's, and again at each new head.
#[derive(Clone, Copy, Default)]
struct Reviews {
    requested: Option<bool>,
    pushes: Option<bool>,
}

impl Reviews {
    fn asked(given: &Json) -> Self {
        let is = |name| match given.field(name) {
            Some(Json::Bool(is)) => Some(*is),
            _ => None,
        };
        Self {
            requested: is("review_requested"),
            pushes: is("new_pushes"),
        }
    }
}

/// The automations' own refusal, as the tool says it.
fn told(planner: &Planner, error: ActError) -> Failure {
    match error {
        ActError::Read(ReadError::Refused {
            by: "AutomationRefused",
            words,
        }) => Failure::Refused(words),
        error => planner.failed(error),
    }
}

/// An automation of the project's, as an agent names it.
struct Found {
    id: String,
    name: String,
    state: String,
    revision: i64,
    /// The person said yes to it as it is.
    approved: bool,
    definition: Value,
}

impl Planner {
    /// A step as an automation keeps it, from the model the agent names, as a plan's are named.
    async fn kept_step(&self, project_id: &str, pick: &Pick, used: &str) -> Result<Value, Failure> {
        let asked = Asked {
            used: Some(used),
            ..Asked::default()
        };
        let step = Box::pin(self.picks.step_of(project_id, pick, asked)).await?;
        let mut kept = json!({ "agentId": step.agent_id, "model": step.model });
        if let Some(effort) = step.effort {
            kept["effort"] = json!(effort);
        }
        Ok(kept)
    }

    /// What each run does, from what it ends in and its reviewer.
    async fn work_of(
        &self,
        project_id: &str,
        ends_in: &str,
        reviewer: Option<Pick>,
        asked: Reviews,
    ) -> Result<Value, Failure> {
        if ends_in == "reviews" {
            let mut work = json!({ "kind": "review" });
            for (name, is) in [
                ("reviewRequested", asked.requested),
                ("newPushes", asked.pushes),
            ] {
                if is == Some(true) {
                    work[name] = json!(true);
                }
            }
            return Ok(work);
        }
        if asked.requested.is_some() || asked.pushes.is_some() {
            return Err(refused(
                "Only an automation that reviews pull requests can filter by requested reviewer or review new pushes.",
            ));
        }
        let review = match reviewer {
            Some(pick) => self.kept_step(project_id, &pick, "its reviewer").await?,
            None => Value::Null,
        };
        let end = (ends_in != "nothing").then_some(ends_in);
        Ok(json!({ "kind": "task", "review": review, "end": end }))
    }

    async fn found(&self, access: &Access, given: &Json) -> Result<Found, Failure> {
        let named = text(given, "automation").unwrap_or_default().to_owned();
        let project_id = access.project_id.clone();
        let read = self.parts.reads.run(Lane::Background, move |connection| {
            let row = automations::find(connection, &project_id, &named)?;
            Ok(Found {
                definition: row.defined()?,
                approved: automations::is_approved(connection, &row.id, row.revision)?,
                id: row.id,
                name: row.name,
                state: row.state,
                revision: row.revision,
            })
        });
        read.await.map_err(|error| told(self, error.into()))
    }

    /// Writes what an agent does of one, as the coordinator, for the thread it was asked in.
    async fn does<T: Send + 'static>(
        &self,
        access: &Access,
        write: impl FnOnce(&Writing<'_>, By<'_>, &At) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, Failure> {
        let at = At::of(&access.project_id, &access.thread_id);
        let instance = self.parts.instance.clone();
        let written = self.parts.ledger.write(None, move |writing| {
            let by = By {
                actor_id: &instance.coordinator_id,
                device_id: &instance.device_id,
            };
            write(writing, by, &at)
        });
        let done = written.await.map_err(|error| told(self, error))?;
        self.automations.changed();
        Ok(done)
    }
}

fn defined(whole: &Value) -> Result<Definition, Failure> {
    Definition::of(whole)
        .ok_or_else(|| refused("Althar can't keep an automation of that. Say it another way."))
}

/// `propose_automation`: one more, which waits for the person to turn it on from its card.
pub(super) async fn propose(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let project_id = &call.access.project_id;
    let name = name_of(text(&given, "name").unwrap_or_default())?;
    let schedule = schedule_of(given.field("when").unwrap_or(&Json::Null))?;
    let lead = Pick::of(given.field("lead").unwrap_or(&Json::Null));
    let lead = planner.kept_step(project_id, &lead, "its lead").await?;
    let reviewer = given
        .field("review")
        .filter(|review| **review != Json::Null);
    let ends_in = text(&given, "ends_in").unwrap_or_default();
    let asked = Reviews::asked(&given);
    let work = planner.work_of(project_id, ends_in, reviewer.map(Pick::of), asked);
    let work = Box::pin(work).await?;
    let definition = defined(&json!({
        "name": name,
        "prompt": js::trim(text(&given, "prompt").unwrap_or_default()),
        "schedule": schedule,
        "zone": local_zone(),
        "lead": lead,
        "work": work,
        "allowEverything": true,
        "minutes": given.field("minutes").map_or(Ok(MINUTES), minutes_of)?,
        "late": "once",
    }))?;
    let when = definition.schedule_in_line();
    let proposed = planner.does(&call.access, move |writing, by, at| {
        automations::propose(writing, by, at, &definition)
    });
    proposed.await?;
    Ok(Answer::Text(format!(
        "Proposed the automation “{name}”, {when}. Nothing runs until the person turns it on from its card, where they can change it first or try it once; they see it there, so don't repeat it. Say in a sentence what each run will do."
    )))
}

/// What each run of one does once changed: as it did, where nothing of it is given.
async fn work_changed(
    planner: &Planner,
    project_id: &str,
    given: &Json,
    was: &Value,
) -> Result<Value, Failure> {
    let asked = Reviews::asked(given);
    let review = given.field("review");
    let is_same = given.field("ends_in").is_none()
        && review.is_none()
        && asked.requested.is_none()
        && asked.pushes.is_none();
    if is_same {
        return Ok(was.clone());
    }
    let reviewed = was["kind"] == "review";
    let ended = match was["end"].as_str() {
        _ if reviewed => "reviews",
        end => end.unwrap_or("nothing"),
    };
    let ends_in = text(given, "ends_in").unwrap_or(ended);
    let kept = &was["review"];
    let reviewer = match review {
        Some(Json::Null) => None,
        Some(review) => Some(Pick::of(review)),
        None if kept.is_null() => None,
        None => Some(Pick {
            agent: kept["agentId"].as_str().map(str::to_owned),
            model: kept["model"].as_str().map(str::to_owned),
            effort: None,
        }),
    };
    let stays = |name: &str| (ends_in == "reviews" && was[name] == true).then_some(true);
    let asked = Reviews {
        requested: asked.requested.or(stays("reviewRequested")),
        pushes: asked.pushes.or(stays("newPushes")),
    };
    Box::pin(planner.work_of(project_id, ends_in, reviewer, asked)).await
}

/// `change_automation`: only what is given, the rest as it is; what reaches further waits for the person.
pub(super) async fn change(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let project_id = &call.access.project_id;
    let now = planner.found(&call.access, &given).await?;
    let mut whole = now.definition;
    let lead = match given.field("lead") {
        Some(lead) => {
            let lead = Pick::of(lead);
            planner.kept_step(project_id, &lead, "its lead").await?
        }
        None => whole["lead"].clone(),
    };
    whole["lead"] = lead;
    if let Some(name) = text(&given, "name") {
        whole["name"] = json!(name_of(name)?);
    }
    if let Some(prompt) = text(&given, "prompt") {
        whole["prompt"] = json!(js::trim(prompt));
    }
    if let Some(when) = given.field("when") {
        whole["schedule"] = schedule_of(when)?;
    }
    whole["work"] = work_changed(&planner, project_id, &given, &whole["work"]).await?;
    if let Some(minutes) = given.field("minutes") {
        whole["minutes"] = json!(minutes_of(minutes)?);
    }
    let definition = defined(&whole)?;
    let name = definition.name().to_owned();
    let (automation_id, revision) = (now.id, now.revision);
    let changed = planner.does(&call.access, move |writing, by, at| {
        let seen = Seen {
            automation_id: &automation_id,
            revision,
        };
        automations::change_for(writing, by.actor_id, at, seen, &definition)
    });
    Ok(Answer::Text(if changed.await?.waits {
        format!(
            "Changed “{name}”. It reaches further than before, so it waits for the person to turn it on again from its card, which shows what changed, with Undo."
        )
    } else {
        format!(
            "Changed “{name}”: it holds from its next run. Its card shows what changed, with Undo; there's no need to repeat it."
        )
    }))
}

/// `pause_automation`: at once, as nothing more runs of it.
pub(super) async fn pause(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let now = planner.found(&call.access, &given).await?;
    let name = now.name;
    if now.state != "on" {
        return Ok(Answer::Text(format!(
            "“{name}” isn't on, so there's nothing to pause."
        )));
    }
    let paused = planner.does(&call.access, move |writing, by, _| {
        automations::pause(writing, by.actor_id, &now.id)
    });
    paused.await?;
    Ok(Answer::Text(format!(
        "Paused “{name}”: nothing of it starts until the person turns it on again. A run under way finishes."
    )))
}

/// Said of one the person hasn't approved as it is: a small card would say only its name and when it runs.
fn waits(name: &str, press: &str) -> Answer {
    Answer::Text(format!(
        "“{name}” waits for the person already: they haven't approved it as it is now, and nobody but them {press}, from its own card, which shows it whole, or in Automations. Point them to it in a sentence."
    ))
}

/// `resume_automation`: asked of the person on a card, whatever they said: only they turn one on, and only as they approved it.
pub(super) async fn resume(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let now = planner.found(&call.access, &given).await?;
    let name = now.name;
    if now.state == "on" {
        return Ok(Answer::Text(format!("“{name}” is on already.")));
    }
    if now.state != "paused" || !now.approved {
        return Ok(waits(&name, "turns it on"));
    }
    let asked = planner.does(&call.access, move |writing, _, at| {
        automations::ask(writing, at, &now.id, Ask::Resume)
    });
    asked.await?;
    Ok(Answer::Text(format!(
        "Asked the person to resume “{name}” on a card: it runs again once they do. Say so in a sentence."
    )))
}

/// `run_automation_now`: at once where the person's message started this turn, their words to do it (ADR-086), and it is on;
/// otherwise a card asks them. One they haven't approved as it is waits for them on its own card.
pub(super) async fn run(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or_default();
    let now = planner.found(&call.access, &given).await?;
    let name = now.name;
    if !now.approved {
        return Ok(waits(&name, "runs it"));
    }
    let of = call.access.clone();
    let said = planner.read(move |connection| persons_words(connection, &of));
    let Some(said) = said.await?.filter(|_| now.state == "on") else {
        let asked = planner.does(&call.access, move |writing, _, at| {
            automations::ask(writing, at, &now.id, Ask::Run)
        });
        asked.await?;
        return Ok(Answer::Text(format!(
            "Asked the person to run “{name}” now on a card: it starts once they do. Say so in a sentence."
        )));
    };
    let running = Box::pin(
        planner
            .automations
            .run_now(&now.id, None, Some(now.revision)),
    );
    running.await.map_err(|error| told(&planner, error))?;
    let started = line(format!(
        "Started a run of “{name}”, as you asked: {}",
        quoted(&said)
    ));
    let says = planner.does(&call.access, move |writing, _, at| {
        add_item(writing, at, &started).map(drop)
    });
    says.await?;
    Ok(Answer::Text(format!(
        "Started a run of “{name}” now. A line in your thread says so; say it in a sentence."
    )))
}
