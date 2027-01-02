//! A task's parts, changed by its lead or the coordinator when the task needs it, each as the person changes it from the parts
//! row (`addPart`, `changePart`, `removePart` and `startChange`, packages/runtime/src/coordinator/taskActions.ts; a task is a
//! conversation plus parts, "Changing parts"). Running an outside author's code is the person's word alone.

use std::sync::atomic::AtomicBool;

use althar_kit::js;
use althar_record::json::Json as Kept;
use althar_record::{fields, set};
use althar_rt_place::projects::new_change::{NewChange, StartedChange};
use althar_rt_place::worktrees::local::{Moved, To};
use althar_rt_read::standing::before_start;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::turns::thread_moves::MovedLead;
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, content};
use althar_rt_workflow::changes::ship::rerouting::Rerouting;
use althar_rt_workflow::plans::Choice;
use althar_rt_workflow::runs::checkouts::Asked as Move;
use althar_rt_workflow::runs::task_places::{Place, TaskPlaced, WORKSPACE};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::acting::threads_saying;
use super::planner::{Named, Planner, Planning, parent_of, text};
use super::pull_requests::its_own;
use crate::moving::{Part, Reads, Shaping};
use crate::picks::Pick;

/// A pull request as a part names it: its link, or its number.
fn pull_request_of(given: &Json) -> Option<String> {
    let asked = given.field("pull_request")?;
    Some(match asked.text() {
        Some(asked) => js::trim(asked).to_owned(),
        None => format!("#{}", written(asked)),
    })
}

fn refused(words: impl Into<String>) -> Failure {
    Failure::Refused(words.into())
}

/// What the person hears of a Ship that didn't go, beside what changed.
fn words_of(failure: Failure) -> String {
    match failure {
        Failure::Refused(words) | Failure::Died(words) => words,
        Failure::Failed(fault) => fault.words.or(fault.message).unwrap_or_default(),
    }
}

/// A line's first letter as it starts one.
fn starting(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// A sentence as it goes on from a task's name.
fn lowered(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|letter| letter.to_ascii_lowercase());
    first.into_iter().chain(letters).collect()
}

/// A plan as where it runs is asked of it.
struct Placed {
    id: String,
    is_proposed: bool,
    is_held: bool,
    /// Its first step still waits for room or its checkout here, not on a worker.
    waits: bool,
}

impl Planner {
    /// Starts another change in a task: its own branch and worktree beside the others, shipped and reviewed on its own. Its
    /// thread marks it as a step in the work.
    async fn starts_change(
        &self,
        access: &Access,
        task: &Named,
        (asked, why): (NewChange, Option<&str>),
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let waits = asked.waits_for.clone();
        let started = Box::pin(self.tasks.start_change(asked)).await;
        let started = started.map_err(|error| self.unchanged(slug, error))?;
        let StartedChange {
            folder_id,
            name,
            branch,
            path,
            toward,
            on,
            elsewhere,
        } = &started;
        let step = fields! {
            "kind" => "new_change",
            "name" => name.as_str(),
            "branch" => branch.as_str(),
            // Named only where it isn't what the task's first change works toward.
            "toward" => match elsewhere {
                true => Kept::from(toward.as_str()),
                false => Kept::Null,
            },
            // Split on its lead's or the coordinator's own choice: Keep them together offers to undo it.
            "by" => match access.role {
                Role::Coordinator => "coordinator",
                _ => "lead",
            },
            "waits" if waits,
        };
        let line = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("New change · {name}, on {branch}."),
            "description" => why.map_or(Kept::Null, Kept::from),
            "step" => step,
        );
        let at = At::of(&access.project_id, &task.thread_id);
        self.write(move |writing| add_item(writing, &at, &line).map(drop))
            .await?;
        // Started by someone else, its lead hears where the change is, as its own tool would have told it.
        if parent_of(access) != Some(task.id.as_str()) {
            let because = why.map(|why| format!(" Why: {why}")).unwrap_or_default();
            let body = format!(
                "A new change of this task, “{name}”, is in {path}, on {branch}, working toward {toward}. Commit its work there; it ships and is reviewed on its own.{because}"
            );
            let payload = fields! {
                "threadId" => task.thread_id.as_str(),
                "change" => folder_id.as_str(),
            };
            let said = (self.moves).said("thread.send", payload, &self.actor_of(access));
            let message = Message {
                quiet: true,
                ..Message::of(
                    said.map_err(|error| self.failed(error))?,
                    &task.thread_id,
                    &body,
                )
            };
            if let Err(error) = self.sessions.send(message).await {
                tracing::warn!(%error, "Could not tell a lead of its task's new change");
            }
        }
        self.touches(task).await?;
        let goes = match on {
            None => format!(", working toward {toward}"),
            Some(on) => format!(", stacked on {on} (its pull request goes into {toward})"),
        };
        Ok(format!(
            "Started a change of {slug}, “{name}”: its worktree is {path}, on {branch}{goes}. Commit its work there, in that folder: it ships, and is reviewed, on its own, and its pull request opens with Ship, or with open_pull_request."
        ))
    }

    /// A part of its shape changed as asked, said in its thread and the caller's, then what comes next, and Ship where asked.
    async fn shapes(
        &self,
        access: &Access,
        given: &Json,
        (task, part): (&Named, Part<'_>),
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let of = Shaping {
            cause: &self.caused(access),
            task,
            project_id: &access.project_id,
            begun: &AtomicBool::new(false),
        };
        let changed = Box::pin(self.moves.change_part(of, part)).await;
        let (did, said) = changed.map_err(|error| self.not_moved(error))?;
        let ships = matches!(given.field("ship"), Some(Json::Bool(true)));
        // Its parts changed already: a Ship refused says why, beside what changed, rather than as if nothing had.
        let after = if ships {
            let asked = (None, Rerouting::default());
            let shipped = Box::pin(self.ships(access, given, task, asked)).await;
            match shipped {
                Ok(said) => format!(" {said}"),
                Err(failure) => format!(" It didn’t ship: {}", words_of(failure)),
            }
        } else {
            let own = parent_of(access) == Some(task.id.as_str());
            let next = self.moves.next_of(task, &access.project_id, own).await;
            next.map_err(|error| self.not_moved(error))?
        };
        let title = format!(
            " Review {slug}'s current title, “{}”, against what it does now. If it no longer fits, call rename_task; its open pull request follows by the project's naming. Keep it if it still fits.",
            task.title
        );
        if said.is_empty() {
            return Ok(format!(
                "Nothing changed: {slug} has those parts already.{title}{after}"
            ));
        }
        let changed = format!("{did}: {}", said.join(", "));
        let what = format!("{} on “{}”", starting(&changed), task.title);
        self.said_on(access, given, task, (what, &changed)).await?;
        Ok(format!(
            "{slug}: {changed}. {}.{title}{after}",
            threads_saying(access, task)
        ))
    }

    /// Checked by, how it ends, or another preset's parts, as a call asks for them; `removing`, taken off.
    async fn shape_asked(
        &self,
        access: &Access,
        given: &Json,
        (task, part, removing): (&Named, &str, bool),
    ) -> Result<String, Failure> {
        let pick = given.field("review").map(|review| match review {
            Json::Null => None,
            review => Some(Pick::of(review)),
        });
        let part = match part {
            "checked_by" => Part::CheckedBy(match &pick {
                _ if removing => Reads::Nobody,
                Some(None) => Reads::Nobody,
                Some(Some(pick)) => Reads::Named(pick),
                None => Reads::Usual,
            }),
            "ending" => {
                let end = match (removing, text(given, "end")) {
                    (true, _) | (false, Some("branch")) => "none",
                    (false, Some(end)) => end,
                    (false, None) => {
                        return Err(refused(format!(
                            "Say how {} ends (end): here, branch, draft or ready.",
                            task.slug
                        )));
                    }
                };
                Part::Ends {
                    end,
                    removed: removing,
                }
            }
            _ => {
                let named = text(given, "preset").filter(|named| !js::trim(named).is_empty());
                let named = named.ok_or_else(|| {
                    refused("Name the preset (preset), as list_presets names it.")
                })?;
                Part::Preset(named, pick.as_ref().map(Option::as_ref))
            }
        };
        self.shapes(access, given, (task, part)).await
    }

    async fn adds_part(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        match text(given, "part").unwrap_or_default() {
            "folder" => {
                // A copy takes its branch where it stands, so nothing is lost on a detached head; one with its branch takes
                // another change, by name.
                let made = self.runs.branches_change(&task.id).await;
                let made = made.map_err(|error| self.not_moved(error.into()))?;
                if !made.is_empty() {
                    self.touches(&task).await?;
                    return Ok(format!(
                        "Took a worktree: {slug}'s work is on {} now.",
                        made.join(" and ")
                    ));
                }
                let Some(name) = text(given, "name") else {
                    return Ok(format!(
                        "{slug} has a worktree with its branch already: to start another change beside it, give it a name."
                    ));
                };
                let asked = NewChange {
                    task_id: task.id.clone(),
                    name: name.to_owned(),
                    actor_id: self.actor_of(access),
                    ..NewChange::default()
                };
                self.starts_change(access, &task, (asked, text(given, "why")))
                    .await
            }
            "reviewing" => match pull_request_of(given) {
                None => Err(refused("Name the pull request it reviews: pull_request.")),
                Some(named) => self.adds_review(access, &task, &named).await,
            },
            "output" => {
                let pull_request = pull_request_of(given)
                    .ok_or_else(|| refused("Name the pull request it follows: pull_request."))?;
                self.follows(access, &task, pull_request).await
            }
            "access" => Err(refused(
                "Every task has its Access: running an outside author’s code is the person’s word alone (Run it). Suggest it to them.",
            )),
            "shelf" => {
                self.shelves(access, &task, text(given, "shelf") == Some("scratch"))
                    .await
            }
            part => {
                let removing =
                    part == "checked_by" && matches!(given.field("review"), Some(Json::Null));
                self.shape_asked(access, given, (&task, part, removing))
                    .await
            }
        }
    }

    /// A pull request it didn't open, as a change of its own. Its branch not based on that one's head, nothing is followed yet:
    /// starting from there is the person's word.
    async fn follows(
        &self,
        access: &Access,
        task: &Named,
        pull_request: String,
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let (cause, asked) = (self.caused(access), pull_request.clone());
        let attaches = (self.moves.changes).attach(cause, task.id.clone(), asked, false);
        let attached = Box::pin(attaches).await;
        let attached = attached.map_err(|error| self.unchanged(slug, error))?;
        if attached.asks {
            let keeps = match attached.own {
                0 => "loses nothing: it has no commits of its own".to_owned(),
                own => format!("keeps its {} of its own, on top of the head", its_own(own)),
            };
            return Ok(format!(
                "Nothing changed yet: {slug}'s branch isn't based on {}'s head. Starting it from there {keeps}. Ask the person; once they agree, call attach_pull_request with start_from_head: true.",
                attached.name
            ));
        }
        self.touches(task).await?;
        Ok(format!(
            "{slug} follows {pull_request} now, as a change of its own."
        ))
    }

    async fn shelves(
        &self,
        access: &Access,
        task: &Named,
        on_scratch: bool,
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let shelf = on_scratch.then_some("scratch");
        let payload = fields! {
            "taskId" => task.id.as_str(),
            "shelf" => shelf.map_or(Kept::Null, Kept::from),
        };
        let said = (self.moves).said("task.shelve", payload, &self.actor_of(access));
        let said = said.map_err(|error| self.failed(error))?;
        let course = self.moves.checkouts.course();
        let shelved = course.shelve(said, &task.id, on_scratch).await;
        shelved.map_err(|error| self.unchanged(slug, error))?;
        Ok(match on_scratch {
            true => format!("{slug} is on Scratch now."),
            false => format!("{slug} is on the board now."),
        })
    }

    async fn plan_placed(&self, task: &Named) -> Result<Option<Placed>, Failure> {
        let id = task.id.clone();
        let read = self.read(move |connection| {
            let plan = "SELECT p.id, p.state = 'proposed', p.starts_at IS NULL,
              p.parameters ->> '$.workerId' IS NULL
              FROM task_plans p WHERE p.task_id = ?1 AND p.state IN ('proposed', 'accepted')
              ORDER BY p.proposed_at DESC, p.rowid DESC LIMIT 1";
            let waits = before_start(connection, &id)?.holdable;
            first(connection, plan, [&id], |row| {
                Ok(Placed {
                    id: row.get(0)?,
                    is_proposed: row.get(1)?,
                    is_held: row.get(2)?,
                    waits: waits && row.get(3)?,
                })
            })
        });
        read.await
    }

    /// Where a task runs, at any stage, by the worker's name as the person says it: a plan not begun yet, counting down or held,
    /// is placed as its card's Runs on places it, a held one staying held.
    async fn runs_on(
        &self,
        access: &Access,
        given: &Json,
        (task, said): (&Named, &str),
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let placing = self.placing_in(&access.project_id, said).await?;
        let place = &placing.name;
        let plan = self.plan_placed(task).await?.ok_or_else(|| {
            refused(format!(
                "{slug} has no plan yet: propose_plan with runs_on plans it to run there."
            ))
        })?;
        let by = self.actor_of(access);
        let choice = Choice {
            runs_on: placing.runs_on.as_deref(),
            chosen_at: None,
            model: text(given, "model"),
        };
        let lines = (
            format!("Placed “{}” on {place}", task.title),
            format!("placed this task on {place}"),
        );
        if plan.is_proposed {
            let held = self.plans.place(&plan.id, &by, choice).await;
            let held = held.map_err(|error| self.unchanged(slug, error))?;
            let problem = self.plans.problem(&plan.id).await;
            let problem = problem.map_err(|error| self.unchanged(slug, error))?;
            let problem = problem.map(|problem| self.words_of(problem));
            self.said_on(access, given, task, (lines.0, &lines.1))
                .await?;
            let lead = match text(given, "model") {
                None => "",
                Some(_) => {
                    " Its lead stays as planned: change_lead changes its model before it starts."
                }
            };
            if plan.is_held {
                let problem =
                    problem.map(|problem| format!(" It can’t start there as it stands: {problem}"));
                return Ok(format!(
                    "{slug} runs on {place} once it starts; it stays held until the person starts it.{}{lead}",
                    problem.unwrap_or_default()
                ));
            }
            return Ok(match held {
                true => format!(
                    "{slug} is placed on {place}, which can’t take it now, so it is held for the person rather than starting: {}{lead}",
                    problem.as_deref().unwrap_or("its card says why.")
                ),
                false => format!("{slug} runs on {place} when its countdown ends.{lead}"),
            });
        }
        if placing.runs_on.is_some() && plan.waits {
            // Its first step still waits here: it starts on the worker now, checked as a start is.
            let placed = self.plans.place(&plan.id, &by, choice).await;
            placed.map_err(|error| self.unchanged(slug, error))?;
            self.said_on(access, given, task, (lines.0, &lines.1))
                .await?;
            return Ok(format!(
                "{slug} hadn’t begun here: it goes to {place} now, and starts there once it has room."
            ));
        }
        let to = match placing.runs_on.as_deref() {
            Some("auto") => {
                return Err(refused(format!(
                    "{slug} has started: it moves to a worker by its name, or to the workspace, not to any free one."
                )));
            }
            to => to.unwrap_or(WORKSPACE),
        };
        let asked = Place {
            task_id: task.id.clone(),
            to: to.to_owned(),
            lead: text(given, "model").map(|model| MovedLead {
                model: Some(model.to_owned()),
                effort: None,
            }),
            from_last_turn: given.field("from_last_turn") == Some(&Json::Bool(true)),
        };
        let placed = Box::pin(self.runs.place(asked, &by)).await;
        Ok(match placed.map_err(|error| self.unchanged(slug, error))? {
            TaskPlaced::Placed(said) => format!("{slug}: {said}"),
            TaskPlaced::Waits(why) => format!("{slug} {}", lowered(&why)),
            TaskPlaced::Same => format!("{slug} runs there already."),
        })
    }

    /// Where it works: a worktree of its own, or the person's checkout.
    async fn moves_folder(
        &self,
        access: &Access,
        task: &Named,
        to: &str,
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let local = to == "checkout";
        let asked = Move {
            task_id: &task.id,
            to: match local {
                true => To::Checkout,
                false => To::Worktree,
            },
            change: None,
            consent: None,
        };
        let cause = self.caused(access);
        let moved = Box::pin(self.moves.checkouts.move_task(&cause, asked)).await;
        Ok(match moved.map_err(|error| self.unchanged(slug, error))? {
            Moved::Moved => format!(
                "{slug} works {} now; its lead starts afresh there.",
                match local {
                    true => "Local, in the person’s checkout",
                    false => "in a worktree of its own",
                }
            ),
            Moved::Waits(why) => format!("{slug} moves once it can: {why}"),
            Moved::Asks { ask, .. } => format!(
                "The person’s checkout is on {}: they answer from the task's header whether to switch it.",
                match &ask.branch {
                    Some(branch) => format!("{branch}, a branch of theirs"),
                    None => "a commit of theirs, on no branch".to_owned(),
                }
            ),
        })
    }

    async fn changes_part(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let part = text(given, "part").unwrap_or_default();
        if !["folder", "access"].contains(&part) {
            // Added, or put on another way, is the same move.
            return self.adds_part(access, given).await;
        }
        let task = self.named(access, text(given, "task")).await?;
        if part == "access" {
            return Err(refused(
                "Running an outside author’s code is the person’s word alone (Run it). Suggest it to them.",
            ));
        }
        if let Some(toward) = given.field("toward") {
            return self.points_at(access, &task, (toward.text(), None)).await;
        }
        if let Some(said) = text(given, "runs_on") {
            return self.runs_on(access, given, (&task, said)).await;
        }
        let to = text(given, "to").ok_or_else(|| {
            refused(
                "Say where it moves (to: worktree or checkout; runs_on: the workspace or a worker), or what it works toward (toward).",
            )
        })?;
        self.moves_folder(access, &task, to).await
    }

    /// The copy it reads of someone's pull request, let go of: `asked` alone, or each. A draft never posted would be lost, so the
    /// person says.
    async fn reviews_no_more(
        &self,
        task: &Named,
        asked: Option<String>,
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let id = task.id.clone();
        let gone = self.write(move |writing| {
            let (drafted, copies) = writing.read(|connection| {
                let drafted = "SELECT id FROM review_drafts WHERE task_id = ?1 AND state IN ('pending', 'failed') LIMIT 1";
                let drafted = first(connection, drafted, [&id], |_| Ok(()))?;
                let ends = asked.as_deref().map(|asked| match asked.strip_prefix('#') {
                    Some(number) => format!("/{number}"),
                    None => asked.to_owned(),
                });
                let copies = "SELECT id FROM folders WHERE task_id = ?1 AND reviewing IS NOT NULL AND access = 'read'
                  AND (?2 IS NULL OR reviewing LIKE '%' || ?2)";
                let copies: Vec<String> = rows(connection, copies, (&id, &ends), |row| row.get(0))?;
                Ok::<_, ActError>((drafted.is_some(), copies))
            })?;
            if drafted {
                return Ok(false);
            }
            let at = writing.timestamp()?;
            for copy in copies {
                let gone = set!("folders"; "state" => "cleaned".to_owned(), "cleaned_at" => at.clone());
                writing.change(&copy, &gone)?;
            }
            touch_task(writing, &id)?;
            Ok(true)
        });
        match gone.await? {
            true => Ok(format!(
                "{slug} reviews that pull request no more: its thread, and any posted review, stay."
            )),
            false => Err(refused(format!(
                "{slug}'s draft review was never posted: removing it would lose it. Ask the person to post or discard it first."
            ))),
        }
    }

    async fn removes_part(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let (slug, cause) = (&task.slug, self.caused(access));
        let changes = &self.moves.changes;
        match text(given, "part").unwrap_or_default() {
            "output" => {
                let asked = pull_request_of(given)
                    .ok_or_else(|| refused("Name the pull request: pull_request."))?;
                // As stop_following is asked, with no why of its own.
                self.stops_following(access, &Json::Null, (&task, &asked))
                    .await
            }
            // Its review off, one under way stopping; or its pull request dropped, back to its branch.
            part @ ("checked_by" | "ending") => {
                self.shape_asked(access, given, (&task, part, true)).await
            }
            "reviewing" => self.reviews_no_more(&task, pull_request_of(given)).await,
            "folder" => {
                // A change named: its folder goes, its branch stays. The task's only worktree: it moves down to a copy.
                if let Some(name) = text(given, "name") {
                    let drops = changes.drop_change(cause, task.id.clone(), name.to_owned());
                    (Box::pin(drops).await).map_err(|error| self.unchanged(slug, error))?;
                    return Ok(format!(
                        "Dropped “{name}”: its folder went, its branch stays."
                    ));
                }
                let leaves = changes.leave_worktree(cause, task.id.clone());
                (Box::pin(leaves).await).map_err(|error| self.unchanged(slug, error))?;
                Ok(format!(
                    "{slug}'s worktree is a copy now: its branch stays, with all its work."
                ))
            }
            "access" => Err(refused(
                "Access isn’t removed: the person says Run it, or stops it.",
            )),
            "shelf" => self.shelves(access, &task, false).await,
            part => self.shape_asked(access, given, (&task, part, false)).await,
        }
    }
}

/// `start_change`.
pub(super) async fn start_change(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let access = &call.access;
    let task = planner.named(access, text(&given, "task")).await?;
    let said = |name| text(&given, name).map(str::to_owned);
    let asked = NewChange {
        task_id: task.id.clone(),
        name: said("name").unwrap_or_default(),
        branch: said("branch"),
        on: said("on"),
        toward: said("toward"),
        repository: said("repository"),
        waits_for: said("waits_for"),
        actor_id: planner.actor_of(access),
    };
    let started = planner.starts_change(access, &task, (asked, text(&given, "why")));
    started.await.map(Answer::Text)
}

/// `add_part`.
pub(super) async fn add_part(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = Box::pin(planner.adds_part(&call.access, &given)).await;
    said.map(Answer::Text)
}

/// `change_part`.
pub(super) async fn change_part(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = Box::pin(planner.changes_part(&call.access, &given)).await;
    said.map(Answer::Text)
}

/// `remove_part`.
pub(super) async fn remove_part(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = Box::pin(planner.removes_part(&call.access, &given)).await;
    said.map(Answer::Text)
}
