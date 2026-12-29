//! The skills a task's lead is given, of the `skills` area (packages/runtime/src/api/skills.ts): listing them, finding and
//! staging one from GitHub, approving it. Checking for updates, rolling back and uninstalling.

use althar_kit::errors::{ErrorCode, SkillRefusedWhy};
use althar_rt_place::agents::tools::{AgentTools, SkillActError, skills};
use althar_rt_store::ReadError;
use althar_skills::github::{Approval, RefAt, ReviewCard, SkillSource, UpdateCheck, parse_source};
use althar_wire::generated::{
    ApproveSkillPayload, FindSkillsPayload, InstalledSkill, RollBackSkillPayload, SkillList,
    SkillReviewCard, SkillUpdate, SkillUpdateAvailable, SkillUpdateCurrent, SkillUpdateFailed,
    SkillsFound, StageSkillPayload, UninstallSkillPayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::skill_act_failed;
use crate::{Asked, Services};

fn tools(services: &Services) -> &AgentTools {
    &services.agents.tools
}

/// A card, as the contract has it: the two are written alike.
fn wired(card: &ReviewCard) -> Result<SkillReviewCard, SkillActError> {
    let read = serde_json::to_value(card).and_then(serde_json::from_value);
    Ok(read.map_err(|error| ReadError::unreadable("a skill's review", error))?)
}

/// `ListSkills`.
pub async fn list_skills((services, _, _): Asked<NoPayload>) -> Answered<SkillList> {
    let listed = tools(&services).in_store(|store| Ok(skills::list(store)?));
    let listed = listed.await.map_err(SkillActError::from);
    listed.map_err(skill_act_failed("ListSkills"))
}

/// Where an address names, and the skills there. A pasted `/tree/` address names its ref and path; GitHub splits them.
async fn found(
    tools: &AgentTools,
    asked: &FindSkillsPayload,
) -> Result<SkillsFound, SkillActError> {
    let Some(parsed) = parse_source(&asked.source) else {
        let refused = ErrorCode::SkillRefused {
            why: SkillRefusedWhy::NotGithub,
            source: Some(asked.source.clone()),
        };
        return Err(SkillActError::Act(refused.into()));
    };
    let (github, repo) = (tools.github(), parsed.repo);
    let RefAt {
        r#ref,
        sha,
        subpath,
    } = match parsed.tree {
        Some(tree) => github.resolve_tree(&repo, &tree).await?,
        None => {
            let r#ref = asked.r#ref.as_deref().unwrap_or("HEAD");
            RefAt {
                r#ref: r#ref.to_owned(),
                sha: github.resolve_ref(&repo, r#ref).await?,
                subpath: None,
            }
        }
    };
    let paths = match subpath {
        Some(subpath) => vec![subpath],
        None => github.find_skills(&repo, &sha).await?,
    };
    Ok(SkillsFound {
        repo,
        r#ref,
        sha,
        paths,
        extra: Default::default(),
    })
}

/// `FindSkills`.
pub async fn find_skills(
    (services, _, payload): Asked<FindSkillsPayload>,
) -> Answered<SkillsFound> {
    let found = found(tools(&services), &payload).await;
    found.map_err(skill_act_failed("FindSkills"))
}

/// `StageSkill`: what a person reads before a version is installed.
pub async fn stage_skill(
    (services, _, payload): Asked<StageSkillPayload>,
) -> Answered<SkillReviewCard> {
    let source = SkillSource {
        repo: payload.repo,
        r#ref: payload.r#ref,
        subpath: payload.subpath,
    };
    let tools = tools(&services);
    let staged = tools.store().stage(tools.github(), &source).await;
    let staged = staged.map_err(SkillActError::from);
    let card = staged.and_then(|card| wired(&card));
    card.map_err(skill_act_failed("StageSkill"))
}

/// `ApproveSkill`.
pub async fn approve_skill(asked: Commanded<ApproveSkillPayload>) -> Answered<InstalledSkill> {
    let given = asked.payload.clone();
    let approval = Approval {
        id: given.id,
        repo: given.repo,
        r#ref: given.r#ref,
        sha: given.sha,
        subpath: given.subpath,
        tree_hash: given.tree_hash,
        replace: given.replace == Some(true),
    };
    let approved = tools(&asked.services).approve_skill(asked.cause(), approval);
    let failed = skill_act_failed(asked.caller.rules.tag);
    approved.await.map_err(failed)
}

/// One check as the window has it. One that can't be checked says why on its own; one that failed for no reason of the
/// person's or GitHub's is in the log too.
fn update(check: UpdateCheck) -> Result<SkillUpdate, SkillActError> {
    Ok(match check {
        UpdateCheck::Current { id, sha } => SkillUpdate::Current(SkillUpdateCurrent {
            id,
            sha,
            ..Default::default()
        }),
        UpdateCheck::Available { id, card } => SkillUpdate::Available(SkillUpdateAvailable {
            id,
            card: wired(&card)?,
            state: Default::default(),
            extra: Default::default(),
        }),
        UpdateCheck::Failed {
            id,
            error,
            unexpected,
        } => {
            if let Some(unexpected) = unexpected {
                tracing::warn!(skill = id, error = %unexpected, "A skill update check did not succeed");
            }
            SkillUpdate::Failed(SkillUpdateFailed {
                id,
                error,
                ..Default::default()
            })
        }
    })
}

/// `CheckSkillUpdates`.
pub async fn check_skill_updates((services, _, _): Asked<NoPayload>) -> Answered<Vec<SkillUpdate>> {
    let tools = tools(&services);
    let checks = tools.store().check_updates(tools.github()).await;
    let checks = checks.map_err(SkillActError::from);
    let updates = checks.and_then(|checks| checks.into_iter().map(update).collect());
    updates.map_err(skill_act_failed("CheckSkillUpdates"))
}

/// `RollBackSkill`.
pub async fn roll_back_skill(asked: Commanded<RollBackSkillPayload>) -> Answered<InstalledSkill> {
    let restored = tools(&asked.services).roll_back_skill(asked.cause(), asked.payload.id.clone());
    let failed = skill_act_failed(asked.caller.rules.tag);
    restored.await.map_err(failed)
}

/// `UninstallSkill`.
pub async fn uninstall_skill(asked: Commanded<UninstallSkillPayload>) -> Answered<()> {
    let removed = tools(&asked.services).uninstall_skill(asked.cause(), asked.payload.id.clone());
    let failed = skill_act_failed(asked.caller.rules.tag);
    removed.await.map_err(failed)
}
