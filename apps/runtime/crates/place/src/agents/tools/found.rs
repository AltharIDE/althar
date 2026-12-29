//! The person's skills, as one list (ADR-097, "Skills"; packages/runtime/src/agents/tools/agentTools.ts, `skillsFound`):
//! those in their agents' own folders, each as sync sees it; those of Claude Code's plugins; those in Althar's store, added
//! from GitHub or on their own, which Althar gives each session itself; and each project's repositories' own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use althar_agents::json::{Fields, entries, fields, parse};
use althar_agents::paths::real;
use althar_agents::servers::SyncedAgent;
use althar_agents::servers::keepers::keeper_of;
use althar_agents::system::Computer;
use althar_kit::js;
use althar_skills::skill::parse_frontmatter;
use althar_skills::store::{Listed, SkillStore, Source};
use althar_wire::generated::{
    ToolHere, ToolRow, ToolRowFrom, ToolRowHere, ToolRowSignIn, ToolRowWay, ToolSignIn, ToolSource,
    ToolSourceFrom,
};
use serde_json::Value;

use super::records::Each;
use super::repositories::Kept;
use super::skill_sync::{self, SkillHere, SkillRecord, text_of};
use super::skills;
use crate::tool_roles::{self, EVERY};

const STORE: &str = "Althar’s store";

/// A skill as Settings lists it, and what holding it back needs: the name its `SKILL.md` gives it, and whether only
/// Althar's store has it.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillFound {
    pub row: ToolRow,
    pub called: Option<String>,
    pub store_only: bool,
}

/// How it stands in each agent, as the wire has it.
pub(super) fn here(each: Each<Option<ToolHere>>) -> ToolRowHere {
    let of = |agent| each[agent].unwrap_or(ToolHere::Missing);
    ToolRowHere {
        claude: of(SyncedAgent::Claude),
        codex: of(SyncedAgent::Codex),
        opencode: of(SyncedAgent::OpenCode),
        extra: Fields::default(),
    }
}

fn skill_here(here: SkillHere) -> ToolHere {
    match here {
        SkillHere::In => ToolHere::In,
        SkillHere::Linked => ToolHere::Added,
        SkillHere::Missing => ToolHere::Missing,
        SkillHere::Out => ToolHere::Out,
        SkillHere::Differs => ToolHere::Differs,
    }
}

/// Which agent a source is, as the wire says it.
pub(super) fn from_agent(agent: SyncedAgent) -> ToolSourceFrom {
    match agent {
        SyncedAgent::Claude => ToolSourceFrom::Claude,
        SyncedAgent::Codex => ToolSourceFrom::Codex,
        SyncedAgent::OpenCode => ToolSourceFrom::Opencode,
    }
}

pub(super) fn source(from: ToolSourceFrom, at: &str) -> ToolSource {
    ToolSource {
        from,
        r#where: at.to_owned(),
        extra: Fields::default(),
    }
}

/// Signed in or not, an agent says of a server alone.
pub(super) fn no_sign_in() -> ToolRowSignIn {
    ToolRowSignIn {
        claude: ToolSignIn::Unknown,
        codex: ToolSignIn::Unknown,
        opencode: ToolSignIn::Unknown,
        extra: Fields::default(),
    }
}

/// What a skill's `SKILL.md` frontmatter says of it: what it is for, and the name it gives itself.
fn front_of(folder: Option<&Path>) -> (String, Option<String>) {
    let text = folder.and_then(|folder| text_of(&folder.join("SKILL.md")));
    let front = text.and_then(|text| parse_frontmatter(&text));
    let said = |key| (front.as_ref()?.text(key)).map(|text| js::trim(text).to_owned());
    let called = said("name").filter(|name| !name.is_empty());
    (said("description").unwrap_or_default(), called)
}

/// The skill folders under one folder, by name: each with a `SKILL.md`, a link to one followed.
fn folders_in(folder: &Path) -> Vec<(String, PathBuf)> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let found = entries.filter_map(|entry| {
        let real = real(&entry.path())?;
        let there = real.join("SKILL.md").exists();
        there.then_some((entry.file_name().into_string().ok()?, real))
    });
    let mut found: Vec<_> = found.collect();
    found.sort();
    found
}

/// A file of Claude Code's as JSON's fields; none of them where it doesn't read.
fn fields_in(path: &Path) -> Fields {
    match text_of(path).and_then(|text| parse(&text).ok()) {
        Some(Value::Object(fields)) => fields,
        _ => Fields::default(),
    }
}

/// The plugins Claude Code has on (`enabledPlugins` in its `settings.json`), by name, each where it is installed
/// (`plugins/installed_plugins.json`).
pub(super) fn enabled_plugins(settings: &Fields, claude: &Path) -> Vec<(String, String)> {
    let enabled = fields(settings.get("enabledPlugins"));
    let on = |key: &str| enabled.and_then(|enabled| enabled.get(key)) == Some(&Value::Bool(true));
    let installed = fields_in(&claude.join("plugins").join("installed_plugins.json"));
    let installed = fields(installed.get("plugins")).map(entries);
    let found = installed
        .into_iter()
        .flatten()
        .filter_map(|(key, installs)| {
            if !on(key) {
                return None;
            }
            // One install for each scope it was installed in (version 2), or the one (version 1).
            let installs = match installs {
                Value::Array(all) => all.as_slice(),
                one => std::slice::from_ref(one),
            };
            let at = installs
                .iter()
                .find_map(|one| one.get("installPath")?.as_str());
            let plugin = key.split('@').next().unwrap_or(key);
            Some((plugin.to_owned(), at?.to_owned()))
        });
    found.collect()
}

/// The skills of the plugins Claude Code has on: each `skills/<name>/SKILL.md`, which Claude Code calls
/// `<plugin>:<name>`. A plugin whose manifest puts its skills elsewhere isn't read. Claude Code alone loads them.
fn plugin_skills(home: &str) -> Vec<(String, String, PathBuf)> {
    let claude = Path::new(home).join(".claude");
    let on = enabled_plugins(&fields_in(&claude.join("settings.json")), &claude);
    let found = on.into_iter().flat_map(|(plugin, at)| {
        let skills = folders_in(&Path::new(&at).join("skills")).into_iter();
        skills.map(move |(name, real)| (plugin.clone(), name, real))
    });
    found.collect()
}

/// The list's own parts, for one skill.
struct Listing<'a> {
    kept: &'a Kept,
    project_id: Option<&'a str>,
}

impl Listing<'_> {
    /// One of the person's own, or a repository's.
    fn row(
        &self,
        name: &str,
        here: ToolRowHere,
        sources: Vec<ToolSource>,
        home: String,
    ) -> ToolRow {
        let roles = &self.kept.roles;
        ToolRow {
            name: name.to_owned(),
            about: String::new(),
            sources,
            roles: roles.of("skill", name, self.project_id, EVERY),
            here,
            off_in: roles.off_in("skill", name),
            repository: None,
            way: ToolRowWay::Command,
            sign_in: no_sign_in(),
            failed: None,
            home: Some(home),
            from: None,
            extra: Fields::default(),
        }
    }
}

/// Every one of them. One in the store and in an agent's folder by the same name is one, the store's: that is the one a
/// session is given. Which roles get each is the person's, every role unless they changed it; one in the store is in none
/// while it is off. Reads each `SKILL.md`: never on a thread that answers.
pub fn skills_found(
    theirs: &Computer,
    folder: &Path,
    kept: &Kept,
    project_id: Option<&str>,
    store: &SkillStore,
) -> Vec<SkillFound> {
    let listing = Listing { kept, project_id };
    let record = SkillRecord::read(folder);
    let plan = skill_sync::plan(theirs, &record);
    let folders = skill_sync::folders(theirs);
    let mut found: BTreeMap<String, SkillFound> = BTreeMap::new();
    for (name, row) in &plan.here {
        // Where it is the person's own: not where sync linked it in, which shows as added.
        let own = |agent: &SyncedAgent| {
            folders[*agent].join(name).join("SKILL.md").exists()
                && record.link(*agent, name).is_none()
        };
        let own: Vec<SyncedAgent> = SyncedAgent::ALL.into_iter().filter(own).collect();
        let first = own.first().copied();
        let real = first.and_then(|agent| real(&folders[agent].join(name)));
        let (about, called) = front_of(real.as_deref());
        let named = |agent: SyncedAgent| keeper_of(agent).skills.named;
        let sources = own
            .iter()
            .map(|agent| source(from_agent(*agent), named(*agent)));
        let home = first.map(|agent| format!("{}/{name}", named(agent)));
        let row = ToolRow {
            about,
            ..listing.row(
                name,
                here(Each::of(|agent| Some(skill_here(row[agent])))),
                sources.collect(),
                home.unwrap_or_default(),
            )
        };
        found.insert(
            name.clone(),
            SkillFound {
                row,
                called,
                store_only: false,
            },
        );
    }
    for (plugin, name, real) in plugin_skills(&theirs.home) {
        let name = format!("{plugin}:{name}");
        if found.contains_key(&name) {
            continue;
        }
        // Sync leaves a plugin's skills to the plugin: an agent that takes no plugin's skills can't be given them. Claude
        // Code calls it by its plugin's name, whatever its SKILL.md says.
        let row = ToolRow {
            about: front_of(Some(&real)).0,
            ..listing.row(
                &name,
                in_those(|agent| keeper_of(agent).skills.plugins),
                vec![source(ToolSourceFrom::Plugin, &plugin)],
                format!("the {plugin} plugin"),
            )
        };
        found.insert(
            name,
            SkillFound {
                row,
                called: None,
                store_only: false,
            },
        );
    }
    for one in store.listed().unwrap_or_default() {
        let Listed::Install(install) = one else {
            continue;
        };
        let theirs = found.remove(&install.id);
        let about = skills::describe(store, &install).ok();
        let about = about.and_then(|said| said.description);
        let about = about.filter(|about| !about.is_empty());
        let (their_about, their_sources, called) = match &theirs {
            Some(one) => (&*one.row.about, &*one.row.sources, one.called.clone()),
            None => ("", &[][..], None),
        };
        let at = source(ToolSourceFrom::Althar, STORE);
        let sources = [std::slice::from_ref(&at), their_sources].concat();
        // Althar gives it to each session itself, whichever agent runs it.
        let everywhere = in_those(|_| true);
        let mut row = listing.row(&install.id, everywhere, sources, STORE.to_owned());
        row.about = about.unwrap_or_else(|| their_about.to_owned());
        // On while any role gets it: off, it is in none.
        if !install.active {
            row.roles = Vec::new();
        }
        row.from = match (install.source, install.repo, install.sha) {
            (Source::Github, Some(repo), Some(sha)) => Some(ToolRowFrom {
                repo,
                subpath: install.subpath.unwrap_or_default(),
                r#ref: install.r#ref.unwrap_or_else(|| sha.clone()),
                sha,
                extra: Fields::default(),
            }),
            _ => None,
        };
        let store_only = theirs.is_none();
        let one = SkillFound {
            row,
            called,
            store_only,
        };
        found.insert(install.id, one);
    }
    let mut found: Vec<SkillFound> = found.into_values().collect();
    found.sort_by(|one, other| js::by_language(&one.row.name, &other.row.name));
    for (project, roots) in &kept.projects {
        listing.repositories(project, roots, &mut found);
    }
    found
}

/// In the agents that take it, and nothing the others can be given.
fn in_those(takes: impl Fn(SyncedAgent) -> bool) -> ToolRowHere {
    let of = |agent| match takes(agent) {
        true => ToolHere::In,
        false => ToolHere::Cant,
    };
    here(Each::of(|agent| Some(of(agent))))
}

impl Listing<'_> {
    /// A project's repositories' own, which Claude Code and OpenCode load from the checkout; Codex reads only
    /// `.agents/skills`.
    fn repositories(&self, project: &str, roots: &[String], found: &mut Vec<SkillFound>) {
        let mut seen: Vec<String> = Vec::new();
        for root in roots {
            for (name, real) in folders_in(&Path::new(root).join(".claude").join("skills")) {
                if seen.contains(&name) {
                    continue;
                }
                let (about, called) = front_of(Some(&real));
                // Every role unless the person changed it: the agent loads it from the checkout whatever Althar says.
                let key = tool_roles::key(&name, Some(project));
                let row = ToolRow {
                    about,
                    roles: (self.kept.roles).of("skill", &key, self.project_id, EVERY),
                    off_in: Vec::new(),
                    repository: Some(project.to_owned()),
                    ..self.row(
                        &name,
                        in_those(|agent| keeper_of(agent).skills.repository),
                        vec![source(ToolSourceFrom::Repository, ".claude/skills")],
                        format!(".claude/skills/{name}"),
                    )
                };
                found.push(SkillFound {
                    row,
                    called,
                    store_only: false,
                });
                seen.push(name);
            }
        }
    }
}
