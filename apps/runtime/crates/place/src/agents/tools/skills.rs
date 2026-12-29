//! Althar's own skill store, as the window lists it and a run is given it (packages/runtime/src/agents/tools/skills.ts;
//! docs/plans/skills-across-harnesses.md). Althar ships no skill: the store holds what the person added from GitHub.

use std::collections::BTreeSet;
use std::path::PathBuf;

use althar_agents::json::Fields;
use althar_agents::registry::{Agent, SkillLayout};
use althar_kit::js;
use althar_skills::runs::{Damaged, Layout, Omitted, Run};
use althar_skills::skill::parse_frontmatter;
use althar_skills::store::{Install, Listed, Review, SkillStore, Source};
use althar_skills::{SkillError, StoreFailed};
use althar_wire::generated::{InstalledSkill, InstalledSkillReview, SkillList, SkillSource};

const UNREADABLE: &str = "Althar can't read this skill's stored files, so runs aren't given it. Install it again to put it right.";

const BROKEN: &str = "Althar can't read what it keeps of this skill, so runs aren't given it.";

/// An install as the window shows it, but what its `SKILL.md` says.
fn view(install: &Install) -> InstalledSkill {
    InstalledSkill {
        id: install.id.clone(),
        source: match install.source {
            Source::Github => SkillSource::Github,
            Source::Local => SkillSource::Local,
        },
        description: None,
        license: None,
        repo: install.repo.clone(),
        subpath: install.subpath.clone(),
        r#ref: install.r#ref.clone(),
        sha: install.sha.clone(),
        tree_hash: install.tree_hash.clone(),
        review: match install.review {
            Review::NotReviewed => InstalledSkillReview::NotReviewed,
            Review::Reviewed => InstalledSkillReview::Reviewed,
        },
        active: install.active,
        can_roll_back: install
            .history
            .as_ref()
            .is_some_and(|past| !past.is_empty()),
        problem: None,
        extra: Fields::default(),
    }
}

/// An install whose record doesn't read: named as it was, given to no run, with what is wrong.
fn broken(id: String) -> InstalledSkill {
    InstalledSkill {
        id,
        source: SkillSource::Local,
        description: None,
        license: None,
        repo: None,
        subpath: None,
        r#ref: None,
        sha: None,
        tree_hash: String::new(),
        review: InstalledSkillReview::NotReviewed,
        active: false,
        can_roll_back: false,
        problem: Some(BROKEN.to_owned()),
        extra: Fields::default(),
    }
}

/// An installed skill as the window lists it, with what its stored `SKILL.md` says.
pub fn describe(store: &SkillStore, install: &Install) -> Result<InstalledSkill, StoreFailed> {
    let files = store.read(&install.tree_hash)?;
    let text = files
        .get("SKILL.md")
        .map(|text| String::from_utf8_lossy(text));
    let front = text.and_then(|text| parse_frontmatter(&text));
    let said = |key| (front.as_ref()?.text(key)).map(|text| js::trim(text).to_owned());
    Ok(InstalledSkill {
        description: said("description"),
        license: said("license"),
        ..view(install)
    })
}

/// The installed skills. Each is kept to itself (ADR-047): one whose record or stored files don't read is listed with what
/// is wrong, and the rest as they are.
pub fn list(store: &SkillStore) -> Result<SkillList, StoreFailed> {
    let one = |listed: Listed| match listed {
        Listed::Install(install) => describe(store, &install).unwrap_or_else(|error| {
            tracing::error!(skill = install.id, %error, "A skill couldn't be listed");
            InstalledSkill {
                problem: Some(UNREADABLE.to_owned()),
                ..view(&install)
            }
        }),
        Listed::Broken { id, problem, at } => {
            let entry = at + 1;
            tracing::error!(entry, problem, "An entry of installs.json doesn't read");
            broken(id)
        }
    };
    Ok(SkillList {
        enabled: true,
        skills: store.listed()?.into_iter().map(one).collect(),
        extra: Fields::default(),
    })
}

/// A skill a run was given: its id and the stored version, by its tree hash, which is what the run's record keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenSkill {
    pub id: String,
    pub tree_hash: String,
}

/// A run's skills, laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSkills {
    /// The folder the agent is pointed at, laid out as its registry entry says.
    pub folder: PathBuf,
    /// The skills it is given, fixed for the run.
    pub given: Vec<GivenSkill>,
    /// Skills left out because the agent lacks something they need.
    pub omitted: Vec<Omitted>,
    /// Skills left out because Althar can't read their stored files, for the run to say.
    pub damaged: Vec<Damaged>,
}

/// The skills Althar selected for one run of an agent, laid out under the store's `runs/<run-id>/<agent>/` for that
/// session alone; none for an agent with no way to be given them. Every agent is given the same active set, less what it
/// can't do. The store is refused inside any of `keep_out_of`, the run's repositories and worktrees, so a misplaced profile
/// cannot put skill files in a checkout. `held` names those the person turned off for the run's role or project: left out,
/// so neither the folder nor the brief has them.
pub fn run_skills(
    store: &SkillStore,
    agent: &Agent,
    run_id: &str,
    keep_out_of: &[PathBuf],
    held: &BTreeSet<String>,
) -> Result<Option<RunSkills>, SkillError> {
    let Some(takes) = &agent.entry().skills else {
        return Ok(None);
    };
    let mut selected = store.active()?;
    selected.retain(|one| !held.contains(&one.id));
    let projected = store.project(&Run {
        id: run_id,
        agent: &agent.id,
        selected: &selected,
        capabilities: &takes.capabilities,
        keep_out_of,
        layout: match takes.layout {
            SkillLayout::ClaudePlugin => Layout::ClaudePlugin,
            SkillLayout::Agents => Layout::Agents,
            SkillLayout::Plain => Layout::Plain,
        },
    })?;
    for Damaged { id, why } in &projected.damaged {
        tracing::error!(skill = id, why, "A skill couldn't be given to a run");
    }
    let given = selected
        .into_iter()
        .filter(|one| projected.projected.contains(&one.id));
    Ok(Some(RunSkills {
        folder: projected.folder,
        given: given
            .map(|one| GivenSkill {
                id: one.id,
                tree_hash: one.tree_hash,
            })
            .collect(),
        omitted: projected.omitted,
        damaged: projected.damaged,
    }))
}
