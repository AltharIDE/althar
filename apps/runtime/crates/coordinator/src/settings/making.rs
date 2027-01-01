//! A change to a section, made as its screen makes it (each section's `write`, packages/runtime/src/coordinator/tools/
//! settingsTools.ts). What git or the disk says is asked first ([`steps`]); the rest is written in the transaction that
//! decides whether it may be, and what it sets going waits until that is kept ([`After`]).

use althar_domain::{ChangeTarget, RepositoryRole};
use althar_kit::errors::ErrorCode;
use althar_record::Writing;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::agents::models::preferences::{
    agents_off, blocked_models, clear_default_effort, prefer, set_agent_off, set_default_effort,
    set_model_blocked,
};
use althar_rt_place::agents::tools::turned_skill;
use althar_rt_place::policy::revisions::{Reviser, latest};
use althar_rt_place::policy::rules::Edits;
use althar_rt_place::projects::repositories::ProjectRepository;
use althar_rt_place::projects::setting::{SetRepository, SettingStep, SetupChange};
use althar_rt_place::projects::{By, Projects};
use althar_rt_place::settings as kept;
use althar_rt_store::{ActError, Instance, ReadError};
use althar_rt_workflow::automations;
use althar_rt_workflow::changes::rules_change::{SetGoing, change_rules};
use althar_rt_workflow::folders::keep_wait;
use althar_rt_workflow::places;
use althar_wire::generated::{ProjectTracker, SetArtifactsHomePayloadHome};
use serde::de::DeserializeOwned;

use super::reading::Ready;
use crate::canvases;

/// A refusal in words of its own, as a tool says it.
pub fn refused(words: impl Into<String>) -> ActError {
    ActError::Read(ReadError::Refused {
        by: "ToolRefused",
        words: words.into(),
    })
}

/// What a change sets going once it is kept.
#[derive(Default)]
pub struct After {
    pub rules: Option<SetGoing>,
    /// The agents turned off as a whole (true) or on again.
    pub agents: Vec<(String, bool)>,
    pub places: bool,
    /// A worker's own number changed.
    pub workers: bool,
    pub folders: bool,
    pub automations: bool,
}

/// Who makes a change, and where.
pub struct Making<'a> {
    pub instance: &'a Instance,
    pub actor_id: &'a str,
    pub project_id: &'a str,
}

/// What of it a value of the wire's is, as the section takes it.
fn as_wire<T: DeserializeOwned>(value: &Json) -> Result<T, ActError> {
    let read = serde_json::from_str(&value.text());
    read.map_err(|error| ReadError::unreadable("a setting", error).into())
}

fn word<'a>(change: &'a Json, key: &str) -> Option<&'a str> {
    change.text_of(key)
}

pub(super) fn words(value: Option<&Json>) -> Vec<String> {
    let items = match value {
        Some(Json::List(items)) => items.as_slice(),
        _ => &[],
    };
    let word = |one: &Json| match one {
        Json::Text(word) => Some(word.clone()),
        _ => None,
    };
    items.iter().filter_map(word).collect()
}

fn switch(change: &Json, key: &str) -> Option<bool> {
    match change.get(key) {
        Some(Json::Bool(on)) => Some(*on),
        _ => None,
    }
}

fn entries<'a>(change: &'a Json, key: &str) -> &'a [(String, Json)] {
    change.get(key).and_then(Json::fields).unwrap_or_default()
}

/// The repository a change names, by its name: refused where the project has none called so, or more than one.
fn named<'a>(ready: &'a Ready, name: &str) -> Result<&'a ProjectRepository, ActError> {
    let mut found = ready.repositories.iter().filter(|one| one.name == name);
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (Some(_), Some(_)) => Err(refused(format!(
            "The project has more than one repository called {name}: which one this is of, the person says on its screen."
        ))),
        (None, _) => {
            let names: Vec<&str> = (ready.repositories.iter())
                .map(|one| one.name.as_str())
                .collect();
            Err(refused(format!(
                "The project has no repository called {name}. Its repositories: {}.",
                names.join(", ")
            )))
        }
    }
}

/// A setup as it is given; what it leaves of the teardown stays.
fn setup(given: &Json) -> Option<SetupChange> {
    given.fields()?;
    Some(SetupChange {
        copy: words(given.get("copy")),
        commands: words(given.get("commands")),
        teardown: given.get("teardown").map(|given| words(Some(given))),
    })
}

/// What a change says of repositories, each part looked at with git and none written. Pushing branches upstream needs the host
/// to say the person can push there, which their screen asks: only what they put back themselves (`back`) may say it.
pub async fn steps(
    projects: &Projects,
    ready: &Ready,
    project_id: &str,
    change: &Json,
    back: bool,
) -> Result<Vec<SettingStep>, ActError> {
    let mut steps = Vec::new();
    for (name, asked) in entries(change, "repositories") {
        let repository = named(ready, name)?;
        let target = word(asked, "changeTarget").and_then(ChangeTarget::from_word);
        if target == Some(ChangeTarget::UpstreamBranch) && !back {
            return Err(refused(format!(
                "Branches upstream are the person's to choose for {name}, on the screen, where Althar checks they can push there."
            )));
        }
        let set = SetRepository {
            role: word(asked, "role").and_then(RepositoryRole::from_word),
            change_target: target,
            ..SetRepository::default()
        };
        steps.extend(projects.setting(project_id, &repository.id, set).await?);
    }
    for (name, asked) in entries(change, "workToward") {
        let repository = named(ready, name)?;
        let branch = match asked {
            Json::Text(branch) => Some(branch.clone()),
            _ => None,
        };
        let set = SetRepository {
            work_toward: Some(branch.clone()),
            ..SetRepository::default()
        };
        let looked = projects.setting(project_id, &repository.id, set).await;
        // As the screen says it: a branch new tasks work toward is one the repository has.
        steps.extend(looked.map_err(|error| match (&error, branch) {
            (ActError::Refused(code), Some(branch))
                if matches!(**code, ErrorCode::BranchNotFound { .. }) =>
            {
                refused(format!(
                    "{name} has no branch {branch}: new tasks work toward one it has."
                ))
            }
            _ => error,
        })?);
    }
    for (name, asked) in entries(change, "setup") {
        let repository = named(ready, name)?;
        let set = SetRepository {
            setup: Some(setup(asked)),
            ..SetRepository::default()
        };
        let looked = projects.setting(project_id, &repository.id, set).await;
        steps.extend(looked?);
    }
    Ok(steps)
}

/// The edits that make a list Althar works out what is wanted of it. What was taken out before stays out, though Althar
/// doesn't work it out just now, unless it is wanted again.
fn edits(worked_out: &[String], wanted: &[String], stood: Option<&Edits>) -> Json {
    let without = |of: &[String], other: &[String]| -> Vec<String> {
        let rest = of.iter().filter(|one| !other.contains(one));
        rest.cloned().collect()
    };
    let taken_out = stood.map_or(&[][..], |edits| &edits.removed);
    let mut removed = without(worked_out, wanted);
    removed.extend(without(taken_out, &[wanted, worked_out].concat()));
    fields! {
        "added" => without(wanted, worked_out),
        "removed" => removed,
    }
}

impl Making<'_> {
    /// Makes a change in a section, each setting of it as its screen's own call does.
    pub fn make(
        &self,
        writing: &Writing<'_>,
        section: &str,
        change: &Json,
        (ready, steps): (&mut Ready, Vec<SettingStep>),
    ) -> Result<After, ActError> {
        let mut after = After::default();
        let by = By {
            instance: self.instance,
            command_id: None,
        };
        for step in steps {
            by.set_repository(writing, self.project_id, step)?;
        }
        match section {
            "project/general" => self.general(writing, &by, change)?,
            "project/code" => self.code(writing, &by, change, ready)?,
            "project/tasks" | "project/rules" => {
                after.rules = self.rules(writing, change, ready)?;
            }
            "project/running" => {}
            "althar/agents" => after.agents = agents(writing, change, ready)?,
            "althar/skills" => self.skills(writing, change, ready)?,
            "althar/computers" => {
                after.workers = workers_at_once(writing, change, ready)?;
            }
            "althar/this-mac" => this_mac(writing, change, &mut after)?,
            "althar/tasks" => every_task(writing, change)?,
            "althar/pull-requests" => pull_requests(writing, change)?,
            _ => {}
        }
        Ok(after)
    }

    fn general(&self, writing: &Writing<'_>, by: &By<'_>, change: &Json) -> Result<(), ActError> {
        if let Some(name) = word(change, "name") {
            by.rename(writing, self.project_id, name)?;
        }
        if let Some(ink) = change.get("ink") {
            by.set_ink(writing, self.project_id, as_wire(ink)?)?;
        }
        Ok(())
    }

    fn code(
        &self,
        writing: &Writing<'_>,
        by: &By<'_>,
        change: &Json,
        ready: &Ready,
    ) -> Result<(), ActError> {
        if let Some(tracker) = change.get("tracker") {
            let tracker: Option<ProjectTracker> = as_wire(tracker)?;
            by.set_tracker(writing, self.project_id, tracker.as_ref())?;
        }
        let Some(asked) = change.get("artifacts") else {
            return Ok(());
        };
        if *asked == Json::Null {
            return canvases::set_home(writing, self.instance, self.project_id, None);
        }
        // What the change leaves out stays as it is; with no place yet, it starts as the first save's would.
        let stands = writing
            .read(|connection| Ok::<_, ActError>(canvases::home(connection, self.project_id)?))?;
        let name = word(asked, "repository").map(str::to_owned);
        let Some(name) = name.or_else(|| stands.as_ref().map(|home| home.repository.clone()))
        else {
            return Err(refused(
                "The project has no place for artifacts yet: name the repository they go in.",
            ));
        };
        let how = word(asked, "how").or(stands.as_ref().map(|home| home.how.as_str()));
        let folder = word(asked, "folder").or(stands.as_ref().map(|home| home.folder.as_str()));
        let follow = switch(asked, "follow").or(stands.as_ref().map(|home| home.follow));
        let home = SetArtifactsHomePayloadHome {
            repository_id: named(ready, &name)?.id.clone(),
            folder: folder.unwrap_or("design/").to_owned(),
            how: as_wire(&Json::from(how.unwrap_or("pr")))?,
            follow: follow.unwrap_or(true),
            extra: Default::default(),
        };
        canvases::set_home(writing, self.instance, self.project_id, Some(&home))
    }

    /// A change to the rules, the sandbox's lists as the edits the screen sends.
    fn rules(
        &self,
        writing: &Writing<'_>,
        change: &Json,
        ready: &Ready,
    ) -> Result<Option<SetGoing>, ActError> {
        let given = change.fields().unwrap_or_default().iter();
        let of_rules = |(key, _): &&(String, Json)| {
            !["workToward", "sandboxCommands", "sandboxHosts"].contains(&key.as_str())
        };
        let mut sent: Vec<_> = given.filter(of_rules).cloned().collect();
        let stood = writing.read(|connection| {
            let kept = latest(connection, self.project_id)?;
            Ok::<_, ActError>(kept.and_then(|kept| kept.rules.sandbox).unwrap_or_default())
        })?;
        let wanted = |key: &str, worked_out: &[String], stood: Option<&Edits>| {
            let wanted = change.get(key)?;
            Some(edits(worked_out, &words(Some(wanted)), stood))
        };
        let reach = &ready.reach;
        let sandbox = fields! {
            "commands" if wanted("sandboxCommands", &reach.commands, stood.commands.as_ref()),
            "hosts" if wanted("sandboxHosts", &reach.hosts, stood.hosts.as_ref()),
        };
        if sandbox.fields().is_some_and(|edits| !edits.is_empty()) {
            sent.push(("sandbox".to_owned(), sandbox));
        }
        if sent.is_empty() {
            return Ok(None);
        }
        sent.push(("projectId".to_owned(), self.project_id.into()));
        sent.push(("commandId".to_owned(), "".into()));
        let reviser = Reviser {
            instance: self.instance,
            actor_id: self.actor_id,
        };
        let changed = change_rules(writing, &reviser, &as_wire(&Json::Fields(sent))?)?;
        Ok(Some(changed.set_going))
    }

    /// The store's own files say which are on, changed before this: here each is recorded, under whoever turned it.
    fn skills(
        &self,
        writing: &Writing<'_>,
        change: &Json,
        ready: &mut Ready,
    ) -> Result<(), ActError> {
        for (id, on) in skills_in(change) {
            let skill = skill_of(ready, id)?;
            skill.on = on;
            turned_skill(writing, self.actor_id, (id, &skill.tree_hash), on)?;
        }
        Ok(())
    }
}

/// The skills a change turns, each on or off.
pub fn skills_in(change: &Json) -> impl Iterator<Item = (&str, bool)> {
    let named = entries(change, "skills").iter();
    named.map(|(id, on)| (id.as_str(), *on == Json::Bool(true)))
}

/// Of a change to the skills, those it turns: each named is there, and one that is so already isn't turned.
pub fn skills_moved(change: &Json, ready: &mut Ready) -> Result<Json, ActError> {
    let mut moved = Vec::new();
    for (id, on) in skills_in(change) {
        if skill_of(ready, id)?.on != on {
            moved.push((id.to_owned(), Json::Bool(on)));
        }
    }
    Ok(fields! { "skills" => Json::Fields(moved) })
}

/// The skill of Althar's store a change names.
pub fn skill_of<'a>(
    ready: &'a mut Ready,
    id: &str,
) -> Result<&'a mut super::reading::Skill, ActError> {
    let Some(skills) = &mut ready.skills else {
        return Err(refused("Skills are off in this Althar."));
    };
    let found = skills.iter_mut().find(|skill| skill.id == id);
    found.ok_or_else(|| refused(format!("{id} is not installed.")))
}

/// The agents' efforts, those turned off as a whole and the models turned off, and which agents turned.
fn agents(
    writing: &Writing<'_>,
    change: &Json,
    ready: &Ready,
) -> Result<Vec<(String, bool)>, ActError> {
    let there = |id: &str| match ready.agents.iter().any(|(_, one)| one.agent_id == id) {
        true => Ok(()),
        false => Err(refused(format!("Althar has no agent called {id}."))),
    };
    for (key, effort) in entries(change, "efforts") {
        let Some((agent, model)) = key.split_once('/').filter(|(agent, _)| !agent.is_empty())
        else {
            return Err(refused(format!(
                "Name each as \"agent/model\": {key} isn't."
            )));
        };
        there(agent)?;
        prefer(writing, agent, |writing| match effort {
            Json::Text(effort) => set_default_effort(writing, agent, model, effort),
            _ => clear_default_effort(writing, agent, model),
        })?;
    }
    let mut turned = Vec::new();
    if let Some(asked) = change.get("agentsOff") {
        let asked = words(Some(asked));
        for id in &asked {
            there(id)?;
        }
        let were = writing.read(|connection| Ok::<_, ActError>(agents_off(connection)?))?;
        for (_, agent) in &ready.agents {
            let id = &agent.agent_id;
            let off = asked.contains(id);
            if off != were.contains(id) {
                prefer(writing, id, |writing| set_agent_off(writing, id, off))?;
                turned.push((id.clone(), off));
            }
        }
    }
    for (id, off) in entries(change, "turnedOff") {
        there(id)?;
        let off = words(Some(off));
        let were = writing.read(|connection| Ok::<_, ActError>(blocked_models(connection, id)?))?;
        let more = off.iter().filter(|model| !were.contains(model));
        let fewer = were.iter().filter(|model| !off.contains(model));
        let moved = (more.map(|model| (model, true))).chain(fewer.map(|model| (model, false)));
        for (model, blocked) in moved {
            prefer(writing, id, |writing| {
                set_model_blocked(writing, id, model, blocked)
            })?;
        }
    }
    Ok(turned)
}

/// Sets each worker's own number a change names: whether it names any.
fn workers_at_once(writing: &Writing<'_>, change: &Json, ready: &Ready) -> Result<bool, ActError> {
    let asked = entries(change, "workersAtOnce");
    let unknown: Vec<&str> = (asked.iter())
        .map(|(worker, _)| worker.as_str())
        .filter(|worker| !ready.workers.iter().any(|one| one == worker))
        .collect();
    if !unknown.is_empty() {
        // No refusal of a tool's own: told as a failure is.
        return Err(ActError::Read(ReadError::Refused {
            by: "Error",
            words: format!("This workspace has no worker {}.", unknown.join(", ")),
        }));
    }
    for (worker, count) in asked {
        places::set_worker_at_once(writing, worker, as_wire(count)?)?;
        kept::say(writing, "workerAgentsAtOnce")?;
    }
    Ok(!asked.is_empty())
}

fn this_mac(writing: &Writing<'_>, change: &Json, after: &mut After) -> Result<(), ActError> {
    if let Some(count) = change.get("agentsAtOnce") {
        places::set_at_once(writing, as_wire(count)?)?;
        kept::say(writing, "agentsAtOnce")?;
        after.places = true;
    }
    if let Some(wait) = change.get("folderWait") {
        keep_wait(writing, as_wire(wait)?)?;
        after.folders = true;
    }
    if let Some(paused) = change.get("automationsPaused") {
        automations::set_all_paused(writing, as_wire(paused)?)?;
        after.automations = true;
    }
    Ok(())
}

/// Those of a change's settings, as the call that sets them takes them; none where it names none.
fn payload<T: DeserializeOwned>(change: &Json, keys: &[&str]) -> Result<Option<T>, ActError> {
    let given = change.fields().unwrap_or_default().iter();
    let given = given.filter(|(key, _)| keys.contains(&key.as_str()));
    let mut given: Vec<_> = given.cloned().collect();
    if given.is_empty() {
        return Ok(None);
    }
    given.push(("commandId".to_owned(), "".into()));
    as_wire(&Json::Fields(given)).map(Some)
}

fn every_task(writing: &Writing<'_>, change: &Json) -> Result<(), ActError> {
    if let Some(to) = change.get("sendMidTurn") {
        kept::set_send_mid_turn(writing, as_wire(to)?)?;
    }
    if let Some(plans) = payload(change, &["countdown", "rounds", "roundsOut"])? {
        kept::set_plans_and_reviews(writing, &plans)?;
    }
    let starts = [
        "end",
        "pushCommits",
        "postScreenshots",
        "resolveConflicts",
        "moveIssues",
        "afterMergeReview",
        "usageLimit",
        "rotateAccounts",
        "accountStrategy",
    ];
    if let Some(starts) = payload(change, &starts)? {
        kept::set_new_project_defaults(writing, &starts)?;
    }
    Ok(())
}

fn pull_requests(writing: &Writing<'_>, change: &Json) -> Result<(), ActError> {
    if let Some(on) = switch(change, "postTeamReviews") {
        kept::set_post_team_reviews(writing, on)?;
    }
    if let Some(on) = switch(change, "coAuthor") {
        kept::set_co_author(writing, on)?;
    }
    if let Some(on) = switch(change, "reviewSeal") {
        kept::set_review_seal(writing, on)?;
    }
    if let Some(style) = change.get("reviewSealStyle") {
        kept::set_review_seal_style(writing, as_wire(style)?)?;
    }
    if let Some(route) = change.get("shipRoute") {
        let route: Option<_> = as_wire(route)?;
        kept::set_ship_route(writing, route.as_ref())?;
    }
    Ok(())
}
