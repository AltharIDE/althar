//! What the coordinator or a lead does with a task's work, as its card's buttons do (packages/runtime/src/coordinator/
//! taskActions.ts; ADR-097, "Matching the window"): pushes it, ships it, opens its pull request, points it at another branch,
//! finds its base again, resolves its conflicts, and keeps two of its changes together. Each is said in both threads where its
//! button's press is.

use althar_kit::errors::{ErrorCode, OpenRefusal, ShipRefusal};
use althar_kit::js;
use althar_record::json::Json as Kept;
use althar_record::{Cause, fields};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_place::worktrees::bases_found::{FoundAgain, find_bases_again};
use althar_rt_read::thread::route_and_reviewable;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::cards::touch_task;
use althar_rt_store::{ActError, Lane};
use althar_rt_workflow::changes::ship::rerouting::Rerouting;
use althar_rt_workflow::choices;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::runs::toward::Toward;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::acting::threads_saying;
use super::planner::{Named, Planner, Planning, parent_of, text};
use super::words::persons_words;

/// How far a Ship goes, as an agent is told.
fn far_said(far: &str) -> &'static str {
    match far {
        "push" => "a push (a draft pull request stays a draft, a new one opens as one)",
        "ready" => {
            "ready for review (an open draft is marked ready, a new pull request opens ready)"
        }
        _ => "a merge, once the checks its target requires pass",
    }
}

/// A commit's hash, whole or its first seven digits at least.
fn is_commit(head: &str) -> bool {
    let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    (7..=64).contains(&head.len()) && head.bytes().all(is_hex)
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// Whether a failure is that code's refusal, as `is` says.
fn refuses(error: &Failed, is: impl FnOnce(&ErrorCode) -> bool) -> bool {
    matches!(error, Failed::Act(ActError::Refused(code)) if is(code))
}

impl Planner {
    /// Why something wasn't done to a task, in the words the window says it in.
    pub(super) fn unchanged(&self, slug: &str, error: impl Into<Failed>) -> Failure {
        self.not_moved(self.moves.plainly(slug, false, error))
    }

    /// What an agent's call causes, by whoever its moves are recorded as done by.
    pub(super) fn caused(&self, access: &Access) -> Cause {
        Cause {
            actor_id: self.actor_of(access),
            command_id: None,
        }
    }

    /// Has the window read a task again, what changed of it being no row of its own.
    pub(super) async fn touches(&self, task: &Named) -> Result<(), Failure> {
        let id = task.id.clone();
        self.write(move |writing| touch_task(writing, &id)).await
    }

    async fn pushes(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let head = text(given, "head").unwrap_or_default();
        if !is_commit(head) {
            return Err(Failure::Refused(format!(
                "head is a commit's hash, as read_task shows {slug}'s branch at."
            )));
        }
        let url = text(given, "pull_request").map(str::to_owned);
        let (changes, cause) = (&self.moves.changes, self.caused(access));
        let pushed = changes.push(cause, task.id.clone(), head.to_owned(), url);
        let url = (Box::pin(pushed).await).map_err(|error| self.unchanged(slug, error))?;
        let what = format!("Pushed “{}” to its pull request", task.title);
        let said = (what, "pushed its commits to its pull request");
        self.said_on(access, given, &task, said).await?;
        Ok(format!(
            "Pushed {slug}'s branch up to {} to {url}: a plain push, nothing forced. {}.",
            short(head),
            threads_saying(access, &task)
        ))
    }

    /// The route of a Ship an agent asks for, on the person's word: what they said of its review and how far, the rest the
    /// task's own, as its card offers it. Never as far as a merge, which is the person's own Ship, or the coordinator's merge on
    /// their word: one their default would merge goes as far as ready for review.
    pub(super) async fn agent_route(
        &self,
        (project_id, task_id): (&str, &str),
        asked: &Rerouting,
    ) -> Result<Route, Failure> {
        let (project, task) = (project_id.to_owned(), task_id.to_owned());
        let own = (self.queries).read_afresh(Lane::Interactive, move |connection, reading| {
            route_and_reviewable(connection, reading, (&project, &task))
        });
        let own = own.await.map_err(|error| self.failed(error))?;
        let (own, reviewable) = own.ok_or_else(|| {
            let why = ShipRefusal::Nothing;
            self.failed(ErrorCode::ShipRefused { why })
        })?;
        Ok(Route {
            // With no reviewer yet, its review is on: a reviewer the turn adds before it ships still reads it.
            review: asked.review.unwrap_or(own.review || !reviewable),
            far: match (&asked.far, own.far.as_str()) {
                (Some(far), _) => far.clone(),
                (None, "merge") => "ready".to_owned(),
                (None, _) => own.far,
            },
        })
    }

    /// A Ship under way takes the route said, from where it stands, as the person's own change of it does; none where none is.
    async fn reroutes(
        &self,
        access: &Access,
        given: &Json,
        (task, asked): (&Named, &Rerouting),
    ) -> Result<Option<String>, Failure> {
        let or_null = |one: Option<Kept>| one.unwrap_or(Kept::Null);
        let payload = fields! {
            "taskId" => task.id.as_str(),
            "review" => or_null(asked.review.map(Kept::from)),
            "far" => or_null(asked.far.as_deref().map(Kept::from)),
        };
        let cause = self.caused(access);
        let said = (self.moves).said("task.route_ship", payload, &cause.actor_id);
        let said = said.map_err(|error| self.failed(error))?;
        let routes = (self.runs).route_ship(cause, task.id.clone(), (asked.clone(), said));
        let route = match Box::pin(routes).await {
            Ok(route) => route,
            Err(error)
                if refuses(&error, |code| {
                    let why = ShipRefusal::NotShipping;
                    *code == ErrorCode::ShipRefused { why }
                }) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(self.unchanged(&task.slug, error)),
        };
        let what = format!("Changed “{}”’s Ship", task.title);
        let said = (what, "changed the route of its Ship");
        self.said_on(access, given, task, said).await?;
        let review = match asked.review == Some(false) && !route.review {
            true => ", without its review (one under way stops)",
            false => "",
        };
        Ok(Some(format!(
            "Changed {}’s Ship: it now goes as far as {}{review}. read_task shows where it stands. {}.",
            task.slug,
            far_said(&route.far),
            threads_saying(access, task)
        )))
    }

    /// Ships a task on the person's word: its own lead's ask waits for its turn to end, so all the turn committed goes.
    pub(super) async fn ships(
        &self,
        access: &Access,
        given: &Json,
        task: &Named,
        (change, asked): (Option<&str>, Rerouting),
    ) -> Result<String, Failure> {
        if (asked.review.is_some() || asked.far.is_some())
            && let Some(said) = self.reroutes(access, given, (task, &asked)).await?
        {
            return Ok(said);
        }
        let slug = &task.slug;
        let own = parent_of(access) == Some(task.id.as_str());
        let of = (access.project_id.as_str(), task.id.as_str());
        let route = self.agent_route(of, &asked).await?;
        let (cause, id) = (self.caused(access), task.id.clone());
        let (changes, change) = (&self.moves.changes, change.map(str::to_owned));
        let shipped = match own {
            true => {
                changes
                    .ship_after_turn(cause, id, change, Some(route))
                    .await
            }
            false => Box::pin(changes.ship(cause, id, change, Some(route))).await,
        };
        shipped.map_err(|error| self.unchanged(slug, error))?;
        let what = format!("Asked to ship “{}”", task.title);
        let said = (what, "asked to ship this task");
        self.said_on(access, given, task, said).await?;
        let ships = match own {
            true => "Althar ships this task once your turn ends".to_owned(),
            false => format!("Shipping {slug}"),
        };
        Ok(format!(
            "{ships}: where its plan has a reviewer before the work ships, the review runs first, over everything since the last one, and the lead settles what it finds; then its commits go up, to the open pull request, or a new one after the last merged or closed. read_task shows where it stands. {}.",
            threads_saying(access, task)
        ))
    }

    /// What a stop or a failure cut short goes out only as the person says so, in this turn: by itself a tool opens the pull
    /// request of work that ended.
    async fn publishes(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let of = access.clone();
        let words = self.read(move |connection| persons_words(connection, &of));
        let by_person = words.await?.is_some();
        let (changes, cause, id) = (&self.moves.changes, self.caused(access), task.id.clone());
        let opened = match by_person {
            true => Box::pin(changes.open_change(cause, id)).await,
            false => Box::pin(changes.open_ended(cause, id)).await,
        };
        if let Err(error) = opened {
            let at_work = refuses(&error, |code| {
                let why = OpenRefusal::Working;
                matches!(code, ErrorCode::NoChangeToOpen { why: is, .. } if *is == why)
            });
            if at_work && !by_person && self.is_cut_short(&task).await? {
                return Err(Failure::Refused(format!(
                    "{slug}’s work was cut short: its pull request opens as it stands only as the person asks, in a message of theirs in this turn, and nothing changed. Ask them; they can open it from its card themselves."
                )));
            }
            return Err(self.unchanged(slug, error));
        }
        let what = format!("Requested a pull request for “{}”", task.title);
        let said = (what, "requested a pull request for this task");
        self.said_on(access, given, &task, said).await?;
        Ok(format!(
            "Althar opens {slug}'s pull request now, as its card's button does: read_task shows it once it is up. {}.",
            threads_saying(access, &task)
        ))
    }

    /// Whether a task's latest run stopped or failed, with nothing of it at work since.
    async fn is_cut_short(&self, task: &Named) -> Result<bool, Failure> {
        let standing = self.moves.standing(&task.id).await;
        let standing = standing.map_err(|error| self.failed(error))?;
        let ended = standing.run_state.is_some_and(|run| run != "succeeded");
        Ok(!standing.busy && ended)
    }

    async fn pushes_branch(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let heads: Vec<(String, String)> = match given.field("heads").and_then(Json::array) {
            Some(heads) => {
                let said = |one: &Json, name| text(one, name).unwrap_or_default().to_owned();
                let heads = heads.iter();
                heads
                    .map(|one| (said(one, "repository"), said(one, "head")))
                    .collect()
            }
            None => {
                let here = self.moves.here(&task.id).await;
                let here = here.map_err(|error| self.failed(error))?.into_iter();
                here.filter_map(|one| Some((one.slug, one.head?))).collect()
            }
        };
        let cause = self.caused(access);
        let pushed = (self.moves.changes).push_branch(cause, task.id.clone(), heads);
        let pushed = (Box::pin(pushed).await).map_err(|error| self.unchanged(slug, error))?;
        if pushed.is_empty() {
            return Ok(format!(
                "Nothing changed: {slug} has no branch here with a remote to push to."
            ));
        }
        let what = format!("Pushed the branch of “{}”", task.title);
        self.said_on(access, given, &task, (what, "pushed this task’s branch"))
            .await?;
        let pushed = pushed.into_iter();
        let pushed: Vec<String> = pushed
            .map(|(branch, remote)| format!("{branch} to {remote}"))
            .collect();
        Ok(format!(
            "Pushed {}, for {slug}: a plain push, nothing forced.",
            pushed.join(" and ")
        ))
    }

    /// Finds a task's base again where its branch meets the branch it works toward, on the person's word, its branch as it is.
    async fn finds_base(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let (parts, by) = (&self.parts, self.actor_of(access));
        let of = (parts.instance.device_id.as_str(), Some(task.id.as_str()));
        let moved = find_bases_again(&self.queries.git, &parts.ledger, of, &by, true).await;
        let moved = moved.map_err(|error| self.failed(error))?;
        self.touches(&task).await?;
        if moved.is_empty() {
            return Ok(format!(
                "Nothing changed: {slug} starts where its branch meets the branch it works toward already, or git can't say where they meet."
            ));
        }
        let said = |one: &FoundAgain| {
            format!(
                "{} in {} (where it meets {}, in place of {})",
                short(&one.base),
                one.name,
                one.toward,
                short(&one.was)
            )
        };
        let moved: Vec<String> = moved.iter().map(said).collect();
        Ok(format!(
            "{slug} starts from {} now; its branch is as it was, and its thread says so.",
            moved.join(" and ")
        ))
    }

    /// Whether its lead resolves conflicts on its own from now, and what already conflicts looked at, where that is new.
    async fn sets_conflicts(
        &self,
        access: &Access,
        task: &Named,
        resolves: Option<bool>,
    ) -> Result<(), Failure> {
        let payload = fields! {
            "taskId" => task.id.as_str(),
            "resolveConflicts" => resolves.map_or(Kept::Null, Kept::from),
        };
        let actor_id = self.actor_of(access);
        let said = (self.moves).said("task.set_conflicts", payload, &actor_id);
        let said = said.map_err(|error| self.failed(error))?;
        let (instance, id) = (self.parts.instance.clone(), task.id.clone());
        let set = self.parts.ledger.write(None, move |writing| {
            let by = Reviser {
                instance: &instance,
                actor_id: &actor_id,
            };
            choices::resolve_conflicts(writing, &by, &said, &id, resolves)
        });
        let set: Result<bool, ActError> = set.await;
        if set.map_err(|error| self.unchanged(&task.slug, error))? {
            self.moves.changes.resolves_conflicts(task.id.clone());
        }
        Ok(())
    }

    async fn resolves(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let slug = &task.slug;
        let mut said: Vec<String> = Vec::new();
        let automatically = given.field("automatically");
        if let Some(asked) = automatically {
            let resolves = match asked {
                Json::Bool(resolves) => Some(*resolves),
                _ => None,
            };
            self.sets_conflicts(access, &task, resolves).await?;
            let how = match resolves {
                None => "as its project says",
                Some(true) => "automatically",
                Some(false) => "only when asked",
            };
            let what = format!("“{}” resolves conflicts {how} now", task.title);
            let here = format!("set this task to resolve conflicts {how}");
            self.said_on(access, given, &task, (what, &here)).await?;
            said.push(format!("{slug} resolves conflicts {how} now."));
        }
        if automatically.is_none() || matches!(given.field("now"), Some(Json::Bool(true))) {
            self.moves.changes.resolve_now(task.id.clone()).await;
            let what = format!("Asked “{}” to resolve its conflicts", task.title);
            let here = "asked this task’s lead to resolve its conflicts";
            self.said_on(access, given, &task, (what, here)).await?;
            said.push(format!(
                "{slug}'s lead is asked to resolve its conflict with the branch it goes into, where it has one."
            ));
        }
        Ok(format!(
            "{} {}.",
            said.join(" "),
            threads_saying(access, &task)
        ))
    }

    /// Points a running task at another branch to work toward, on the person's word, as its header does.
    pub(super) async fn points_at(
        &self,
        access: &Access,
        task: &Named,
        (toward, change): (Option<&str>, Option<&str>),
    ) -> Result<String, Failure> {
        let toward = toward.map(js::trim).filter(|toward| !toward.is_empty());
        let asked = Toward {
            task_id: &task.id,
            toward,
            change,
            by_lead: parent_of(access) == Some(task.id.as_str()),
            actor_id: &self.actor_of(access),
        };
        let said = Box::pin(self.runs.work_toward(asked)).await;
        let said = said.map_err(|error| self.unchanged(&task.slug, error))?;
        self.touches(task).await?;
        Ok(match said.is_empty() {
            true => format!("{} works toward that already: nothing changed.", task.slug),
            false => said.join(" "),
        })
    }

    /// Keeps them together: one change's commits carried onto another's, before either ships.
    async fn joins(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = self.named(access, text(given, "task")).await?;
        let change = text(given, "change").unwrap_or_default();
        let into = text(given, "into");
        let (cause, changes) = (self.caused(access), &self.moves.changes);
        let (id, onto) = (task.id.clone(), into.map(str::to_owned));
        let joined = changes.join(cause, id, change.to_owned(), onto);
        (Box::pin(joined).await).map_err(|error| self.unchanged(&task.slug, error))?;
        self.touches(&task).await?;
        let into = into.map_or("the task’s first change".to_owned(), |into| {
            format!("“{into}”")
        });
        Ok(format!(
            "Kept “{change}” together with {into}: its commits are on that change's branch, its folder went, and its branch stays."
        ))
    }
}

/// `push_task`.
pub(super) async fn push_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.pushes(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `ship_task`.
pub(super) async fn ship_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let access = &call.access;
    let task = planner.named(access, text(&given, "task")).await?;
    let asked = Rerouting {
        review: match given.field("review") {
            Some(Json::Bool(review)) => Some(*review),
            _ => None,
        },
        far: text(&given, "far").map(str::to_owned),
    };
    let asked = (text(&given, "change"), asked);
    let said = Box::pin(planner.ships(access, &given, &task, asked)).await;
    said.map(Answer::Text)
}

/// `open_task_pull_request`.
pub(super) async fn open_task_pull_request(
    planning: Planning,
    call: Call,
) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.publishes(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `push_task_branch`.
pub(super) async fn push_task_branch(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.pushes_branch(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `find_base_again`.
pub(super) async fn find_base_again(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.finds_base(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `resolve_conflicts`.
pub(super) async fn resolve_conflicts(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.resolves(&call.access, &given).await;
    said.map(Answer::Text)
}

/// `work_toward`.
pub(super) async fn work_toward(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let access = &call.access;
    let task = planner.named(access, text(&given, "task")).await?;
    let asked = (text(&given, "toward"), text(&given, "change"));
    let said = planner.points_at(access, &task, asked).await;
    said.map(Answer::Text)
}

/// `join_changes`.
pub(super) async fn join_changes(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.joins(&call.access, &given).await;
    said.map(Answer::Text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_a_commits_hash() {
        assert!(is_commit("0a1b2c3"));
        assert!(is_commit(&"f".repeat(64)));
        for not in ["0a1b2c", "0A1B2C3", "main", "g123456", ""] {
            assert!(!is_commit(not), "{not}");
        }
        assert!(!is_commit(&"f".repeat(65)));
    }
}
