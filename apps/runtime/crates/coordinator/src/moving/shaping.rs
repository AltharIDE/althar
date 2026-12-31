//! A task's parts changed at any time, either way (a task is a conversation plus parts; `presetTo`, `reviewTo`,
//! `reviewAfterMergeTo` and `endTo`, packages/runtime/src/coordinator/taskActions.ts): its review and when it reads the work, how
//! it ends, and another preset's parts all at once. Its lead stays, and its brief: it is under way.

use althar_kit::errors::{ErrorCode, PersonRequiredWhy};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Cause, fields};
use althar_rt_place::agents::accounts::limits::Ranking;
use althar_rt_place::agents::models::preferences::is_agent_off;
use althar_rt_place::agents::models::presets::{Preset, pick_of, presets_in};
use althar_rt_place::worktrees::local::{Moved, To};
use althar_rt_read::thread::end_of;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, content};
use althar_rt_workflow::changes::records::seen_of;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::runs::checkouts::Asked as Move;
use althar_rt_workflow::runs::record::Planned;
use althar_rt_workflow::runs::reshaping::Reshape;
use althar_rt_workflow::runs::team::{Reviews, Team, TeamAsked, review_off_takes_word};
use althar_tools::failure::Failure;
use althar_wire::generated::{PresetPartsChecked, PresetPartsFolder, PresetPartsShelf};

use super::words::push_refused;
use super::{Moves, Named, NotMoved, task_of};
use crate::picks::{Asked, Pick};

/// The refusals a person caused or can put right, which leave a task as it was (`expected`, packages/runtime/src/store/words/
/// words.ts): the ones a change of a task's parts can meet.
const EXPECTED: &[&str] = &[
    "ChangeRefused",
    "ReviewRefused",
    "ChangedSinceSeen",
    "NotInWorkspace",
    "NoChangeToOpen",
    "TaskRefused",
    "NotConnected",
    "CliSignedOut",
    "CliUnanswered",
    "CliElsewhere",
    "OtherAccount",
    "NotARepository",
    "RepositoriesNeeded",
    "BranchNotFound",
    "BranchRefused",
    "RepositoryRefused",
    "FolderRefused",
    "NotFound",
    "UnknownAgent",
    "SessionRunning",
    "NoSession",
];

const NO_REVIEWER: &str = "No agent can review it now: each is out of usage or signed out. Name one with review, or try once one is back.";

fn refused(words: impl Into<std::borrow::Cow<'static, str>>) -> NotMoved {
    Failed::Refused(words.into()).into()
}

/// How it ends, in a few words.
fn ending_words(end: Option<&str>) -> &'static str {
    match end {
        None => "ending on its branch, its repository on no code host Althar knows",
        Some("here") => "nothing going up until it ships",
        Some("none") => "ending with its branch",
        Some("ready") => "ending in a pull request ready for review",
        Some(_) => "ending in a draft pull request",
    }
}

fn has_no_pull_request(end: Option<&str>) -> bool {
    matches!(end, Some("none" | "here"))
}

/// A review's step of a plan, on or off.
fn review_of(planned: &Planned, skipped: bool) -> Json {
    fields! {
        "key" => "review",
        "agentId" => planned.agent_id.as_str(),
        "model" => planned.model.clone(),
        "effort" if planned.effort.clone(),
        "skipped" => skipped,
    }
}

/// Its model as people know it, and its effort where it names one.
fn named(names: &ModelNames, planned: &Planned) -> String {
    names.with_effort(&PlanStep {
        key: StepKey::Review,
        agent_id: planned.agent_id.clone(),
        model: planned.model.clone(),
        effort: planned.effort.clone(),
        skipped: false,
    })
}

/// How a task's review is asked for.
enum Checked {
    /// Before it ships, by the one named or as the project's rules pick.
    Before(Option<Pick>),
    /// Only once it merged.
    After(Option<Pick>),
    Off,
}

/// Who changes a task's parts, and the task.
#[derive(Clone, Copy)]
pub(crate) struct Shaping<'a> {
    pub cause: &'a Cause,
    pub task: &'a Named,
    pub project_id: &'a str,
}

/// What a preset makes of a task: its name, and what changed, in a few words each.
pub struct Shaped {
    pub name: String,
    pub said: Vec<String>,
}

impl Moves {
    /// A failure in the words the window says it in: that nothing changed where that is certain, as for a refusal the person can
    /// put right. One of Althar's own goes on as it came (`plainly`).
    pub(crate) fn plainly(&self, slug: &str, error: impl Into<Failed>) -> NotMoved {
        let error = error.into();
        let tag = match &error {
            Failed::Act(ActError::Refused(code) | ActError::Said { code, .. }) => code.tag(),
            Failed::Act(ActError::Called { reason, .. }) => reason,
            Failed::Act(ActError::Read(althar_rt_store::ReadError::NotFound { .. })) => "NotFound",
            Failed::Push(push) => return refused(push_refused(push)),
            _ => return error.into(),
        };
        match EXPECTED.contains(&tag) {
            true => refused(format!(
                "Nothing changed for {slug}: {}",
                (self.says)(error)
            )),
            false => error.into(),
        }
    }

    async fn team(&self, task: &Named) -> Result<Team, NotMoved> {
        let slug = &task.slug;
        let team = self.runs.team(&task.id, &task.thread_id).await?;
        let team = team.ok_or_else(|| {
            refused(format!(
                "{slug} has no plan yet: propose_plan plans it, with its review and its ending."
            ))
        })?;
        match team.lead {
            Some(_) => Ok(team),
            None => Err(refused(format!("{slug} has no lead in its plan."))),
        }
    }

    async fn names(&self) -> Result<ModelNames, NotMoved> {
        Ok(ModelNames::read(&self.picks.limits).await?)
    }

    /// The reviewer a task takes: the one named; else the one its plan had where that is another model than its lead's, and its
    /// agent isn't turned off since; else the one the project's rules pick, another maker's than the lead's, with room.
    async fn reviewer(
        &self,
        of: Shaping<'_>,
        team: &Team,
        pick: Option<&Pick>,
    ) -> Result<Planned, NotMoved> {
        if let Some(pick) = pick {
            let asked = Asked {
                used: Some("the review"),
                ..Asked::default()
            };
            let step = self.picks.step_of(of.project_id, pick, asked).await;
            let step = step.map_err(|failure| match failure {
                Failure::Refused(words) | Failure::Died(words) => refused(words),
                Failure::Failed(fault) => {
                    refused(fault.words.or(fault.message).unwrap_or_default())
                }
            })?;
            return Ok(Planned {
                agent_id: step.agent_id,
                model: step.model,
                effort: step.effort,
            });
        }
        let lead = team.lead.as_ref();
        let other = |had: &Planned| {
            lead.is_none_or(|lead| had.agent_id != lead.agent_id || had.model != lead.model)
        };
        if let Some(had) = team.review.as_ref().and_then(Planned::of).filter(other) {
            let agent_id = had.agent_id.clone();
            let off = self.read(move |connection| is_agent_off(connection, &agent_id));
            if !off.await? {
                return Ok(had);
            }
        }
        let ranking = Ranking {
            project_id: Some(of.project_id),
            other: lead.map(Planned::choice),
            ..Ranking::default()
        };
        let free = self.picks.limits.free(ranking).await.unwrap_or_default();
        let free = free.ok_or_else(|| refused(NO_REVIEWER))?;
        Ok(Planned {
            agent_id: free.agent_id,
            model: free.model,
            effort: None,
        })
    }

    async fn skips_review(&self, of: Shaping<'_>) -> Result<(), NotMoved> {
        let actor_id = of.cause.actor_id.as_str();
        let payload = fields! { "taskId" => of.task.id.as_str() };
        let said = self.said("task.skip_review", payload, actor_id)?;
        let skipped = Box::pin(self.runs.skip_review(&of.task.id, said.cause())).await;
        skipped.map_err(|error| self.plainly(&of.task.slug, error))
    }

    async fn reshapes(&self, of: Shaping<'_>, change: Reshape) -> Result<Option<String>, NotMoved> {
        let reshaped = (self.runs).reshape(&of.task.id, &of.cause.actor_id, change);
        reshaped
            .await
            .map_err(|error| self.plainly(&of.task.slug, error))
    }

    /// Its review before it ships, as asked: put on, or taken off (none), one under way stopping and nothing reading it after
    /// the merge either. What changed, in a few words each.
    async fn review_to(
        &self,
        of: Shaping<'_>,
        checked: Option<Option<Pick>>,
        at_ship: bool,
    ) -> Result<Vec<String>, NotMoved> {
        let team = self.team(of.task).await?;
        let changes = |steps: Vec<Json>| {
            let asked = TeamAsked {
                task_id: of.task.id.clone(),
                steps,
                actor_id: of.cause.actor_id.clone(),
                at_ship,
                word: true,
            };
            let changed = Box::pin(self.runs.change_team(asked));
            async move {
                changed
                    .await
                    .map_err(|error| self.plainly(&of.task.slug, error))
            }
        };
        let Some(pick) = checked else {
            let after = team.says("reviewAfterMerge");
            if team.is_accepted {
                self.skips_review(of).await?;
            }
            if after {
                let change = Reshape {
                    after_merge: Some(None),
                    ..Reshape::default()
                };
                self.reshapes(of, change).await?;
            }
            let off = team.review.map(|mut review| {
                review.set_before("skipped", true, &[]);
                review
            });
            let changed = changes(off.into_iter().collect()).await?;
            return Ok(match changed.review.is_none() && !after {
                true => Vec::new(),
                false => vec!["no review".to_owned()],
            });
        };
        let reviewer = self.reviewer(of, &team, pick.as_ref()).await?;
        let changed = changes(vec![review_of(&reviewer, false)]).await?;
        let Some(review) = changed.review else {
            return Ok(Vec::new());
        };
        let when = match review.when {
            Reviews::Now => "",
            Reviews::NextRound => ", from its next round",
            Reviews::NextShip => ", reading what ships next",
        };
        let named = named(&self.names().await?, &reviewer);
        Ok(vec![format!("reviewer set to {named}{when}")])
    }

    /// Its review only once it merged (the fast lane's).
    async fn review_after_merge_to(
        &self,
        of: Shaping<'_>,
        pick: Option<Pick>,
    ) -> Result<Vec<String>, NotMoved> {
        let team = self.team(of.task).await?;
        let reviewer = self.reviewer(of, &team, pick.as_ref()).await?;
        let names = self.names().await?;
        let named_so = named(&names, &reviewer);
        let has = team.review.as_ref().and_then(Planned::of);
        if team.says("reviewAfterMerge") && has.is_some_and(|has| named(&names, &has) == named_so) {
            return Ok(Vec::new());
        }
        // The timing asked for is kept before a review under way stops: its run may publish at once.
        let change = Reshape {
            after_merge: Some(Some(review_of(&reviewer, true))),
            ..Reshape::default()
        };
        self.reshapes(of, change).await?;
        // Nothing waits on it before the merge: one under way stops.
        if team.is_accepted {
            self.skips_review(of).await?;
        }
        Ok(vec![format!("review after merge set to {named_so}")])
    }

    /// How it ends, as asked, and what that does to a pull request it has open: marked ready where it ends ready. Where it ends
    /// with its branch or here (a change stepped back to prototyping, say), it stays open as it is and nothing more goes to it
    /// until the task ends in a pull request again, when the same one carries on. One ready already stays so where it ends as a
    /// draft: no host Althar knows turns one back. `chosen`: the person's own ending rather than the project's, which a preset
    /// saved from the task keeps. What changed, in a few words each.
    async fn end_to(
        &self,
        of: Shaping<'_>,
        end: Option<&str>,
        chosen: bool,
    ) -> Result<Vec<String>, NotMoved> {
        let change = Reshape {
            end: Some(end.map(str::to_owned)),
            chosen: Some(chosen),
            ..Reshape::default()
        };
        let was = self.reshapes(of, change).await?;
        let was = was.as_deref();
        let mut said = Vec::new();
        if was != end {
            said.push(ending_words(end).to_owned());
        }
        for (name, url, draft) in self.pulls_open(&of.task.id).await? {
            if end == Some("ready") && draft {
                let marks =
                    (self.changes).mark_ready(of.cause.clone(), of.task.id.clone(), Some(url));
                Box::pin(marks)
                    .await
                    .map_err(|error| self.plainly(&of.task.slug, error))?;
                said.push(format!("{name} marked ready for review"));
            } else if has_no_pull_request(end) {
                if !has_no_pull_request(was) {
                    said.push(format!(
                        "{name} stays open as it is, and nothing more goes to it until it ends in a pull request again"
                    ));
                }
            } else if has_no_pull_request(was) {
                said.push(format!("its work goes on in {name} again"));
            } else if end == Some("draft") && !draft {
                said.push(format!(
                    "{name} stays ready for review, and the next opens as a draft"
                ));
            }
        }
        Ok(said)
    }

    /// A task's pull requests that are open, as last seen: each as a line names it, its address, and whether it is a draft.
    async fn pulls_open(&self, task_id: &str) -> Result<Vec<(String, String, bool)>, NotMoved> {
        let task = task_id.to_owned();
        let open = self.read(move |connection| {
            let open = seen_of(connection, &task)?
                .into_iter()
                .filter(|one| one.is_open());
            Ok(open
                .map(|one| (one.name(), one.url().to_owned(), one.draft()))
                .collect())
        });
        Ok(open.await?)
    }

    /// How a task ends with a preset's parts, and whether that is the project's word: a copy's work stays here; a built-in
    /// preset's pull request is as the project says, as a plan made from it ends: on its branch, with nothing going up, where no
    /// host Althar knows has it.
    async fn preset_end(
        &self,
        of: Shaping<'_>,
        preset: &Preset,
    ) -> Result<(Option<String>, bool), NotMoved> {
        let own = preset.parts.end.as_ref().map(|end| end.as_str().to_owned());
        let ends_on_branch = own.as_deref().is_none_or(|end| end == "none");
        let follows = own.is_none() || (preset.builtin && !ends_on_branch);
        if preset.parts.folder == PresetPartsFolder::Copy && ends_on_branch {
            return Ok((Some("here".to_owned()), follows));
        }
        if !follows {
            return Ok((own, false));
        }
        let (project, task) = (of.project_id.to_owned(), of.task.id.clone());
        let end = (self.queries).read_cards(Lane::Interactive, move |connection, reading| {
            end_of(connection, reading, (&project, &task))
        });
        Ok((end.await?, true))
    }

    /// Whether a preset's parts would do to a task what only the person's word does, as their own window gives it and a socket
    /// never does: mark an open draft pull request of its ready, stop the review its run has before it ships, or drop the one it
    /// has after the merge.
    async fn takes_persons_word(
        &self,
        of: Shaping<'_>,
        preset: &Preset,
        end: Option<&str>,
    ) -> Result<bool, NotMoved> {
        let open = self.pulls_open(&of.task.id).await?;
        if end == Some("ready") && open.iter().any(|(_, _, draft)| *draft) {
            return Ok(true);
        }
        let team = self.team(of.task).await?;
        let checked = &preset.parts.checked;
        Ok(*checked != PresetPartsChecked::Before
            && review_off_takes_word(
                &team.plan,
                team.is_accepted,
                *checked == PresetPartsChecked::None,
            ))
    }

    /// A worktree with its branch where it works in a copy; Local or a worktree as the preset says. One that works in a copy
    /// keeps the worktree it has, with its work.
    async fn folder_to(
        &self,
        of: Shaping<'_>,
        preset: &Preset,
        team: &Team,
    ) -> Result<Vec<String>, NotMoved> {
        let mut said = Vec::new();
        if preset.parts.folder == PresetPartsFolder::Copy {
            return Ok(said);
        }
        let made = self.runs.branches_change(&of.task.id).await?;
        if !made.is_empty() {
            let task = of.task.id.clone();
            self.write(move |writing| touch_task(writing, &task))
                .await?;
            said.push(format!("a worktree, on {}", made.join(" and ")));
        }
        let local = preset.parts.folder == PresetPartsFolder::Local;
        let is_local = team.plan.text_of("worksIn") == Some("checkout");
        if !team.is_accepted || is_local == local {
            return Ok(said);
        }
        let asked = Move {
            task_id: &of.task.id,
            to: match local {
                true => To::Checkout,
                false => To::Worktree,
            },
            change: None,
            consent: None,
        };
        let moved = Box::pin(self.checkouts.move_task(of.cause, asked)).await;
        let moved = moved.map_err(|error| self.plainly(&of.task.slug, error))?;
        let place = match local {
            true => "Local",
            false => "a worktree of its own",
        };
        said.push(match moved {
            Moved::Moved => place.to_owned(),
            Moved::Waits(_) => format!("{place} once it can"),
            Moved::Asks { .. } => {
                "Local once the person says whether to switch their checkout".to_owned()
            }
        });
        Ok(said)
    }

    async fn shelf_to(
        &self,
        of: Shaping<'_>,
        on_scratch: bool,
    ) -> Result<Option<String>, NotMoved> {
        let task = of.task.id.clone();
        let sits = self.read(move |connection| {
            let shelf = "SELECT shelf FROM tasks WHERE id = ?1";
            first(connection, shelf, [&task], |row| {
                row.get::<_, Option<String>>(0)
            })
        });
        if sits.await?.flatten().is_some() == on_scratch {
            return Ok(None);
        }
        let shelf = on_scratch.then_some("scratch");
        let payload = fields! {
            "taskId" => of.task.id.as_str(),
            "shelf" => shelf.map_or(Json::Null, Json::from),
        };
        let said = self.said("task.shelve", payload, &of.cause.actor_id)?;
        let shelved = (self.checkouts.course()).shelve(said, &of.task.id, on_scratch);
        shelved
            .await
            .map_err(|error| self.plainly(&of.task.slug, error))?;
        Ok(Some(match on_scratch {
            true => "on Scratch".to_owned(),
            false => "on the board".to_owned(),
        }))
    }

    /// Another preset's parts, at once: where it works, who checks it and when, its ending, and where it sits. Without the
    /// person's `word`, refused before anything changes where it would do what only their word does.
    pub(crate) async fn preset_to(
        &self,
        of: Shaping<'_>,
        asked: &str,
        word: bool,
    ) -> Result<Shaped, NotMoved> {
        let (project, slug) = (of.project_id.to_owned(), &of.task.slug);
        let presets = self.read(move |connection| presets_in(connection, Some(&project)));
        let wanted = js::trim(asked).to_lowercase();
        let is_it = |one: &Preset| one.id == asked || one.name.to_lowercase() == wanted;
        let preset = presets.await?.into_iter().find(is_it).ok_or_else(|| {
            refused(format!(
                "There’s no preset “{asked}”. list_presets names them."
            ))
        })?;
        let team = self.team(of.task).await?;
        // A review of someone's pull request is its own; work never becomes one.
        let reads = team.says("reads");
        if (preset.parts.reviews == Some(true)) != reads {
            return Err(refused(match reads {
                true => format!(
                    "{slug} reviews someone else’s pull request: to fix what it found here, add_part takes a worktree for it."
                ),
                false => format!(
                    "Review a PR reads someone else’s pull request: add_review gives {slug} one to review."
                ),
            }));
        }
        let (end, follows) = self.preset_end(of, &preset).await?;
        let end = end.as_deref();
        if !word && self.takes_persons_word(of, &preset, end).await? {
            let why = PersonRequiredWhy::Socket;
            return Err(ActError::from(ErrorCode::PersonRequired { why }).into());
        }
        let mut said = self.folder_to(of, &preset, &team).await?;
        let change = Reshape {
            small_change: Some(preset.id == "builtin:small-change"),
            ..Reshape::default()
        };
        self.reshapes(of, change).await?;
        // Its ending set before its review changes: a review stopped ends its run, which sends the work up as the task ends
        // then, and never as it did.
        let ends = self.end_to(of, end, !follows).await?;
        let reviewer = preset.parts.reviewer.as_deref().map(|named| {
            let pick = pick_of(named);
            Pick {
                model: pick.model,
                agent: Some(pick.agent_id),
                effort: None,
            }
        });
        // A review the preset puts on reads the work at its next Ship, even where a pull request of it is open already: its lead
        // builds it now, and its review reads what it built.
        let checked = match preset.parts.checked {
            PresetPartsChecked::Before => Checked::Before(reviewer),
            PresetPartsChecked::After => Checked::After(reviewer),
            PresetPartsChecked::None => Checked::Off,
        };
        said.extend(match checked {
            Checked::Before(pick) => self.review_to(of, Some(pick), true).await?,
            Checked::After(pick) => self.review_after_merge_to(of, pick).await?,
            Checked::Off => self.review_to(of, None, false).await?,
        });
        said.extend(ends);
        let on_scratch = preset.parts.shelf == PresetPartsShelf::Scratch;
        said.extend(self.shelf_to(of, on_scratch).await?);
        Ok(Shaped {
            name: preset.name,
            said,
        })
    }

    /// The person's own press on a task of another preset (`ShapeTask`): said in its thread, where it changed anything.
    pub async fn shape(
        &self,
        cause: &Cause,
        (task_id, preset): (&str, &str),
        word: bool,
    ) -> Result<(), NotMoved> {
        let id = task_id.to_owned();
        let task = self.read(move |connection| {
            let project = "SELECT project_id FROM tasks WHERE id = ?1";
            let project: Option<String> = first(connection, project, [&id], |row| row.get(0))?;
            let Some(project) = project else {
                return Ok(None);
            };
            Ok(task_of(connection, &project, &id)?.map(|task| (project, task)))
        });
        let gone = || refused("That task isn’t here any more.");
        let (project_id, task) = task.await?.ok_or_else(gone)?;
        let of = Shaping {
            cause,
            task: &task,
            project_id: &project_id,
        };
        let shaped = self.preset_to(of, preset, word).await?;
        if shaped.said.is_empty() {
            return Ok(());
        }
        let name = shaped.name;
        let vowel = name.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']);
        let article = if vowel { "an" } else { "a" };
        let line = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("You made it {article} {name}: {}", shaped.said.join(", ")),
        );
        let at = At::of(&project_id, &task.thread_id);
        self.write(move |writing| add_item(writing, &at, &line).map(drop))
            .await?;
        Ok(())
    }
}
