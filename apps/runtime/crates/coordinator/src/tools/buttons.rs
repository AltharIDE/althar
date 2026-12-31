//! The rest of the window's buttons on a task the coordinator or a lead has, each as its button does (ADR-097, "Matching the
//! window"; packages/runtime/src/coordinator/taskActions.ts): its stuck step's card, what it waits for, its place in the line,
//! and a pull request it follows.

use althar_kit::js;
use althar_rt_place::projects::waits::{Came, Waited, blockers_of, stop_waiting, wait_for};
use althar_rt_store::ActError;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_workflow::plans::up_next::Moved;
use althar_rt_workflow::runs::answering::StuckSaid;
use althar_rt_workflow::runs::carrying::{Picked, StepAnswer};
use althar_rt_workflow::runs::stuck_info::StepKind;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use serde_json::Value;

use super::acting::{Asked, because_of, line as notice, threads_saying};
use super::planner::{Named, Planner, Planning, text};
use crate::moving::{Given, Stuck, TaskMove, stuck_of};
use crate::picks::{self, Pick};

/// Where a stuck step's card offers no other try on the agent it had: the lead's own work went wrong, which it is told about
/// instead.
const TELL_FIRST: [&str; 5] = ["no_report", "round_limit", "stalled", "looping", "refused"];

/// The titles of tasks, as a line names them.
fn titles<'a>(tasks: impl IntoIterator<Item = &'a Named>) -> String {
    let titles = tasks.into_iter().map(|one| format!("“{}”", one.title));
    titles.collect::<Vec<_>>().join(" and ")
}

/// A pull request by its number, as add_part takes it: `#12` or `12`.
fn number_of(reference: &str) -> Option<u64> {
    let digits = reference.strip_prefix('#').unwrap_or(reference);
    let all = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    all.then(|| digits.parse().ok()).flatten()
}

/// What a task's review after its merge comes to, by what holds for it: of its own say, or of its project's rule.
fn after_merge_words(is_its_own: bool, holds: &str) -> String {
    let rule = match holds {
        "none" if is_its_own => return "it isn’t reviewed after it merges".to_owned(),
        "none" => return "the project’s rule requests no review after the merge".to_owned(),
        "all" => "any finding comes back",
        _ => "only blocking and major findings come back",
    };
    match is_its_own {
        true => format!("it is reviewed after it merges, and {rule}"),
        false => format!("requested after-merge reviews follow the project’s rule: {rule}"),
    }
}

impl Planner {
    async fn tasks_of(
        &self,
        access: &Access,
        given: &Json,
        name: &str,
    ) -> Result<Vec<Named>, Failure> {
        let mut tasks = Vec::new();
        for one in given.field(name).and_then(Json::array).unwrap_or_default() {
            tasks.push(self.task_of(access, one.text().unwrap_or_default()).await?);
        }
        Ok(tasks)
    }

    async fn waits_for_tasks(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let named = text(given, "task").unwrap_or_default();
        let target = self.task_of(access, named).await?;
        let on = self.tasks_of(access, given, "on").await?;
        let stop = self.tasks_of(access, given, "stop").await?;
        if on.is_empty() && stop.is_empty() {
            return Err(Failure::Refused(
                "Name the tasks it waits for (on), or stops waiting for (stop).".to_owned(),
            ));
        }
        let why = because_of(text(given, "why"));
        let who = self.who_of(access, &target).await?;
        let (by, at) = (
            self.actor_of(access),
            At::of(&access.project_id, &target.thread_id),
        );
        let (task, wanted, unwanted) = (target.clone(), on, stop.clone());
        let done = self.write(move |writing| {
            let ids: Vec<String> = wanted.iter().map(|one| one.id.clone()).collect();
            let waited = wait_for(writing, &task.id, &ids, &by)?;
            let mut stopped = Vec::new();
            for one in &unwanted {
                if stop_waiting(writing, &task.id, &one.id, &by)? {
                    stopped.push(one.id.clone());
                }
            }
            let added = |one: &&Named| {
                let is = |waited: &Waited| waited.on == one.slug && waited.came == Came::Added;
                waited.iter().any(is)
            };
            let line = |what: String| {
                let line = notice(format!("{who} {what}{why}"));
                add_item(writing, &at, &line).map(drop)
            };
            let added: Vec<&Named> = wanted.iter().filter(added).collect();
            if !added.is_empty() {
                line(format!("made it wait for {}", titles(added)))?;
            }
            if !stopped.is_empty() {
                let gone = unwanted.iter().filter(|one| stopped.contains(&one.id));
                line(format!("stopped it waiting for {}", titles(gone)))?;
            }
            Ok::<_, ActError>((waited, stopped))
        });
        let (waited, stopped) = done.await?;
        let id = target.id.clone();
        let read = self.read(move |connection| {
            let mut now = Vec::new();
            for on in blockers_of(connection, &id)? {
                let of = "SELECT slug, state FROM tasks WHERE id = ?1";
                now.extend(first(connection, of, [&on], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?);
            }
            let run = "SELECT id FROM runs WHERE task_id = ?1 LIMIT 1";
            Ok((now, first(connection, run, [&id], |_| Ok(()))?.is_some()))
        });
        let (now, started) = read.await?;
        let mut said: Vec<String> = Vec::new();
        for one in waited {
            match one.came {
                Came::Refused(why) => said.push(format!("Not {}: {why}", one.on)),
                Came::Merged => said.push(format!(
                    "{} has merged already: nothing to wait for.",
                    one.on
                )),
                Came::Added | Came::Waits => {}
            }
        }
        let not = stop.iter().filter(|one| !stopped.contains(&one.id));
        said.extend(not.map(|one| format!("It didn’t wait for {}.", one.slug)));
        let slug = &target.slug;
        let now: Vec<String> = now
            .into_iter()
            .map(|(on, state)| match state.as_str() {
                "done" => format!("{on} (merged)"),
                "abandoned" => format!("{on} (abandoned: the person decides)"),
                _ => on,
            })
            .collect();
        said.push(match now.is_empty() {
            true => format!("{slug} waits for no task now."),
            false => format!("{slug} waits for {}.", now.join(", ")),
        });
        if started {
            said.push("It has started already: waiting only holds a plan that hasn’t.".to_owned());
        }
        Ok(said.join(" "))
    }

    /// Answers a task's stuck step, as its card's buttons do: at once, as none of them can't be undone.
    async fn answers_step(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let named = text(given, "task").unwrap_or_default();
        let task = self.task_of(access, named).await?;
        let slug = &task.slug;
        let id = task.id.clone();
        let call = self.read(move |connection| stuck_of(connection, &id));
        let Some(Stuck { id, info }) = call.await? else {
            return Ok(format!(
                "Nothing changed: {slug} has no stuck step waiting on the person."
            ));
        };
        let (step, why) = (info.step(), info.why());
        let cant = |why: &str| {
            let step = step.as_str();
            Failure::Refused(format!("{slug}’s stuck step is its {step}: {why}"))
        };
        // A lead waiting on the person is answered by them, with the answer they give it; none of the card's other ways apply.
        if why == "waiting_on_person" {
            return Err(cant(
                "it waits for the person’s answer: they answer it in the task, and their answer starts it again.",
            ));
        }
        let again = |agent_id: &str| {
            StepAnswer::Retry(Picked {
                agent_id: agent_id.to_owned(),
                ..Picked::default()
            })
        };
        let (asked, answer) = match text(given, "answer").unwrap_or_default() {
            "as_is" | "skip_review" => {
                if step != StepKind::Review {
                    return Err(cant(
                        "only a review’s card accepts it as it is or skips it. stop_task or settle_task settle the task instead.",
                    ));
                }
                // The card's one button: Accept it as it is where the review ran out of rounds, else Skip the review.
                match why {
                    "round_limit" => (TaskMove::AsIs, StepAnswer::Abandon),
                    _ => (TaskMove::SkipReview, StepAnswer::Abandon),
                }
            }
            "again" if step == StepKind::Publish => (TaskMove::Again, again("althar")),
            "again" => {
                let Some(agent_id) = info.agent_id() else {
                    return Err(cant(
                        "it had no agent to try again: hand it on to one (hand_on).",
                    ));
                };
                if step != StepKind::Review && TELL_FIRST.contains(&why) {
                    return Err(cant(
                        "its card doesn’t offer trying the lead again, since its work went wrong: the person tells the lead what to do, or it is handed on.",
                    ));
                }
                (TaskMove::Again, again(agent_id))
            }
            "hand_on" => {
                if step == StepKind::Publish {
                    return Err(cant(
                        "Althar opens the pull request itself: try it again instead.",
                    ));
                }
                let Some(agent) = text(given, "agent") else {
                    return Err(cant(
                        "name the agent to hand it to (agent), and its model where it has several.",
                    ));
                };
                // The agent by its name or its id, and its model as list_models writes it or by the agent's id: refused here, not
                // on a card.
                let pick = Pick {
                    agent: Some(agent.to_owned()),
                    model: text(given, "model").map(str::to_owned),
                    effort: text(given, "effort").map(str::to_owned),
                };
                let keep = picks::Asked {
                    keep_agent: true,
                    ..picks::Asked::default()
                };
                let to = self.picks.step_of(&access.project_id, &pick, keep).await?;
                let picked = Picked {
                    agent_id: to.agent_id,
                    account_id: None,
                    model: to.model,
                    effort: to.effort,
                };
                (TaskMove::HandOn, StepAnswer::Retry(picked))
            }
            _ => return Err(cant("answer it as_is, skip_review, again or hand_on.")),
        };
        let with = Asked {
            why: text(given, "why"),
            given: Given {
                attention_id: Some(id),
                answer: Some(StuckSaid::Goes(answer)),
                ..Given::default()
            },
            ..Asked::default()
        };
        self.acts(access, &task, asked, with).await
    }

    async fn moves_to_front(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let moved = Box::pin(self.plans.move_to(&task.id, 0, &self.actor_of(access))).await;
        let moved = moved.map_err(|error| self.failed(error))?;
        if moved == Moved::None {
            return Ok(format!(
                "Nothing changed: {slug} isn't in Up next, waiting for a place among the agents at work or with a plan waiting to start."
            ));
        }
        let what = format!("Moved “{}” to the front of the line", task.title);
        let said = (what, "moved this task to the front of the line");
        self.said_on(access, given, &task, said).await?;
        Ok(match moved {
            Moved::Started => format!(
                "{slug}'s plan started, first in line: it goes on as soon as an agent's place frees, or now where one is free."
            ),
            _ => format!(
                "{slug} is first in line now: it goes on when the next agent's place frees."
            ),
        })
    }

    async fn starts_anyway(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let started = self.busy.start_now(&task.id).await;
        if !started.map_err(|error| self.failed(error))? {
            return Ok(format!(
                "Nothing changed: nothing of {slug} waits for a place among the agents at work."
            ));
        }
        let what = format!("Started “{}” anyway", task.title);
        let said = (what, "started this task anyway, whatever places are free");
        self.said_on(access, given, &task, said).await?;
        Ok(format!(
            "{slug} starts now, as the person's own start does, whatever places are free."
        ))
    }

    /// Skips the review of a task's work under way, as its menu does.
    async fn skips_review(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let of = (&task, access.project_id.as_str());
        let skipped = Box::pin(self.moves.skip_review(&self.cause_of(access), of)).await;
        skipped.map_err(|error| self.not_moved(error))?;
        let what = format!("Skipped the review of “{}”", task.title);
        let said = (what, "skipped this task’s review");
        self.said_on(access, given, &task, said).await?;
        Ok(format!(
            "Skipped {}'s review: it is ready once its lead is done, with no review. {}.",
            task.slug,
            threads_saying(access, &task)
        ))
    }

    /// Whether a task is reviewed after it merges, or by its project's rule.
    async fn reviews_after_merge(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let review = text(given, "review").filter(|review| *review != "project");
        let of = (&task, access.project_id.as_str());
        let by = self.cause_of(access);
        let set = self.moves.set_review_after_merge(&by, of, review);
        let holds = Box::pin(set).await.map_err(|error| self.not_moved(error))?;
        let title = &task.title;
        let said = match review {
            Some("none") => (
                format!("No review after “{title}” merges"),
                "dropped its review after the merge",
            ),
            Some(_) => (
                format!("A review after “{title}” merges"),
                "kept a review after the merge",
            ),
            None => (
                format!("“{title}”’s review after its merge goes by the project’s rule"),
                "left its review after the merge to the project’s rule",
            ),
        };
        self.said_on(access, given, &task, said).await?;
        Ok(format!(
            "{}: {}. {}.",
            task.slug,
            after_merge_words(review.is_some(), &holds),
            threads_saying(access, &task)
        ))
    }

    async fn stops_following(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let asked = text(given, "pull_request").unwrap_or_default();
        // By its link, or its number: one the task doesn't follow is said, and nothing changes.
        let (link, number) = (js::trim(asked).to_owned(), number_of(js::trim(asked)));
        let id = task.id.clone();
        let followed = self.read(move |connection| {
            let links = "SELECT snapshot FROM external_links WHERE task_id = ?1 AND kind = 'change' AND listening = 1
              ORDER BY created_at DESC";
            rows(connection, links, [&id], |row| row.get::<_, String>(0))
        });
        let followed = followed.await?.into_iter().find_map(|snapshot| {
            let seen: Value = serde_json::from_str(&snapshot).ok()?;
            let url = seen.get("url")?.as_str()?;
            let numbered = number.is_some() && seen.get("number").and_then(Value::as_u64) == number;
            (url == link || numbered).then(|| url.to_owned())
        });
        let Some(url) = followed else {
            return Err(Failure::Refused(format!(
                "{slug} doesn't follow {asked}: nothing changed."
            )));
        };
        let cause = self.cause_of(access);
        let stopped = self
            .moves
            .changes
            .stop_listening(cause, &task.id, &url)
            .await;
        stopped.map_err(|error| self.failed(error))?;
        let what = format!("“{}” no longer follows {asked}", task.title);
        let here = format!("stopped following {asked}");
        self.said_on(access, given, &task, (what, &here)).await?;
        Ok(format!(
            "{slug} no longer follows {asked}: its reviews, comments and checks aren't heard any more. attach_pull_request follows it again."
        ))
    }
}

/// `wait_for_tasks`.
pub(super) async fn wait_for_tasks(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.waits_for_tasks(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `answer_stuck_step`.
pub(super) async fn answer_stuck_step(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = Box::pin(planner.answers_step(&call.access, &given)).await;
    said.map(Answer::Text)
}

/// `move_to_front`.
pub(super) async fn move_to_front(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = Box::pin(planner.moves_to_front(&call.access, &given)).await;
    said.map(Answer::Text)
}

/// `start_anyway`.
pub(super) async fn start_anyway(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.starts_anyway(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `stop_following`.
pub(super) async fn stop_following(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.stops_following(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `skip_review`.
pub(super) async fn skip_review(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.skips_review(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `review_after_merge`.
pub(super) async fn review_after_merge(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.reviews_after_merge(&call.access, &given).await;
    said.map(Answer::Text)
}

#[cfg(test)]
mod tests {
    use super::after_merge_words;

    #[test]
    fn a_review_after_the_merge_is_said_by_whose_word_it_goes() {
        assert_eq!(
            after_merge_words(true, "major"),
            "it is reviewed after it merges, and only blocking and major findings come back"
        );
        assert_eq!(
            after_merge_words(true, "none"),
            "it isn’t reviewed after it merges"
        );
        assert_eq!(
            after_merge_words(false, "all"),
            "requested after-merge reviews follow the project’s rule: any finding comes back"
        );
        assert_eq!(
            after_merge_words(false, "none"),
            "the project’s rule requests no review after the merge"
        );
    }
}
