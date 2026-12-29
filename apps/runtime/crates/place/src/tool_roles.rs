//! Which roles get each server or skill, where the person changed it: for every project, and for a project of their
//! choosing (packages/runtime/src/agents/tools/agentTools.ts, `rolesOf`, `setToolRoles`, `setToolInProject`). Kept as one
//! setting.

use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::ToolRole;
use rusqlite::Connection;

use crate::settings;

/// What the person chose of a server or a skill: the roles that get it in every project, and in each they chose for.
type Named = Vec<(String, Json)>;

/// The kinds of thing chosen for, in the order they are kept.
const KINDS: [&str; 2] = ["server", "skill"];

/// Every role, in the order they are shown: who gets what is the person's own, unless they changed it.
pub const EVERY: &[ToolRole] = &[ToolRole::Lead, ToolRole::Reviewer, ToolRole::Coordinator];

/// Whether it is a list of roles.
fn is_roles(value: &Json) -> bool {
    matches!(value, Json::List(roles) if roles.iter().all(|role| matches!(role, Json::Text(_))))
}

/// A choice as it is kept, its fields in their order; none where it isn't one.
fn choice(value: &Json) -> Option<Json> {
    let fields = value.fields()?;
    let mut read = Named::new();
    for name in ["all", "projects"] {
        let Some((_, said)) = fields.iter().find(|(field, _)| field == name) else {
            continue;
        };
        let reads = match name {
            "all" => is_roles(said),
            _ => said.fields()?.iter().all(|(_, roles)| is_roles(roles)),
        };
        if !reads {
            return None;
        }
        read.push((name.to_owned(), said.clone()));
    }
    Some(Json::Fields(read))
}

/// The choices of each kind, each as it is kept; none where the setting isn't one Althar writes. A choice that doesn't read
/// stays among the others as it is, and gives no role: who was kept from it isn't known.
fn read(text: Option<&str>) -> Option<[Named; 2]> {
    let Some(text) = text else {
        return Some(Default::default());
    };
    let kept = Json::parse(text).ok()?;
    kept.fields()?;
    let of = |kind: &str| -> Option<Named> {
        let Some(named) = kept.get(kind) else {
            return Some(Named::new());
        };
        let each = |(name, value): &(String, Json)| {
            let read = choice(value).unwrap_or_else(|| value.clone());
            (name.clone(), read)
        };
        Some(named.fields()?.iter().map(each).collect())
    };
    let [server, skill] = KINDS.map(of);
    Some([server?, skill?])
}

/// Puts a named value where it stands, or last.
fn put(named: &mut Named, name: &str, value: Json) {
    match named.iter_mut().find(|(there, _)| there == name) {
        Some((_, there)) => *there = value,
        None => named.push((name.to_owned(), value)),
    }
}

/// The setting's text, as it is kept.
fn kept(connection: &Connection) -> Result<Option<String>, ReadError> {
    let sql = "SELECT value FROM settings WHERE key = ?1";
    first(connection, sql, [settings::AGENT_TOOLS.0], |row| row.get(0))
}

/// What the roles of a repository's own server or skill are kept by: never the same as the person's of the same name.
pub fn key(name: &str, repository: Option<&str>) -> String {
    match repository {
        Some(project_id) => format!("@{project_id}/{name}"),
        None => name.to_owned(),
    }
}

/// The person's choices, as they are kept; none where they can't be read, and then no role gets anything, as who was kept
/// from what isn't known.
#[derive(Clone, Debug)]
pub struct ToolRoles(Option<[Named; 2]>);

impl ToolRoles {
    pub fn read(connection: &Connection) -> Result<Self, ReadError> {
        let read = read(kept(connection)?.as_deref());
        if read.is_none() {
            tracing::error!(
                "Which roles get what doesn't read, so no role gets any server or skill"
            );
        }
        Ok(Self(read))
    }

    /// Refused where they can't be read, before anything that goes with a change to them is made.
    pub fn readable(&self) -> Result<(), ReadError> {
        self.0.as_ref().map(drop).ok_or_else(unread)
    }

    fn choice(&self, kind: &str, name: &str) -> Option<&Json> {
        let mut kinds = KINDS.iter().zip(self.0.as_ref()?);
        let (_, named) = kinds.find(|(of, _)| **of == kind)?;
        let (_, choice) = named.iter().find(|(there, _)| there == name)?;
        Some(choice)
    }

    /// Which roles get a server or a skill here: a project's own choice, else the one for every project, else `fallback`
    /// (every role for the person's own; none for a repository's own server). None where the choice doesn't read.
    pub fn of(
        &self,
        kind: &str,
        key: &str,
        project_id: Option<&str>,
        fallback: &[ToolRole],
    ) -> Vec<ToolRole> {
        let kept = self.choice(kind, key);
        if self.0.is_none() || kept.is_some_and(|kept| choice(kept).is_none()) {
            return Vec::new();
        }
        let choice = kept;
        let its = project_id.and_then(|id| choice?.get("projects")?.get(id));
        match its.or_else(|| choice?.get("all")) {
            Some(Json::List(chosen)) => {
                let is = |role: &ToolRole| {
                    let named = |one: &Json| matches!(one, Json::Text(one) if one == role.as_str());
                    chosen.iter().any(named)
                };
                EVERY.iter().copied().filter(is).collect()
            }
            _ => fallback.to_vec(),
        }
    }

    /// The projects a server or a skill is pressed out in: whose own choice is no role at all.
    pub fn off_in(&self, kind: &str, name: &str) -> Vec<String> {
        let projects = self.choice(kind, name);
        let projects = projects.and_then(|choice| choice.get("projects")?.fields());
        let out = projects
            .into_iter()
            .flatten()
            .filter(|(_, chosen)| match chosen {
                Json::List(roles) => roles.is_empty(),
                _ => false,
            });
        out.map(|(project_id, _)| project_id.clone()).collect()
    }
}

/// Changes the choices of one kind, and says the setting changed.
fn change(
    writing: &Writing<'_>,
    kind: &str,
    change: impl FnOnce(&mut Named),
) -> Result<(), ActError> {
    keep(writing, kind, change)?;
    Ok(settings::say(writing, "agentTools")?)
}

/// Nothing is changed of what doesn't read: the choices kept in it would be lost.
fn unread() -> ReadError {
    let words =
        "Althar can’t read which roles get your servers and skills, so it changes none of it.";
    ReadError::Refused {
        by: "Error",
        words: words.to_owned(),
    }
}

/// Changes the choices of one kind.
fn keep(
    writing: &Writing<'_>,
    kind: &str,
    change: impl FnOnce(&mut Named),
) -> Result<(), ActError> {
    let kept = writing.read(|connection| kept(connection).map_err(ActError::from))?;
    let mut roles = read(kept.as_deref()).ok_or_else(unread)?;
    if let Some((_, named)) = KINDS.iter().zip(&mut roles).find(|(of, _)| **of == kind) {
        change(named);
    }
    let [server, skill] = roles;
    let text = fields! { "server" => Json::Fields(server), "skill" => Json::Fields(skill) }.text();
    Ok(settings::keep(writing, settings::AGENT_TOOLS, Some(text))?)
}

/// The fields of one of the values under a name; none where it isn't there, or has none.
fn its(named: &Named, name: &str) -> Named {
    let value = named.iter().find(|(there, _)| there == name);
    let fields = value.and_then(|(_, value)| value.fields());
    fields.unwrap_or_default().to_vec()
}

/// One of a kind's choices, its fields; none of one that doesn't read, which is chosen afresh.
fn chosen(named: &Named, name: &str) -> Named {
    let kept = named.iter().find(|(there, _)| there == name);
    let read = kept.and_then(|(_, kept)| choice(kept));
    read.and_then(|read| read.fields().map(<[_]>::to_vec))
        .unwrap_or_default()
}

/// Which roles get a server or a skill: in every project, or in one of their own choosing.
pub fn set_roles(
    writing: &Writing<'_>,
    (kind, key): (&str, &str),
    chosen: &[ToolRole],
    project_id: Option<&str>,
) -> Result<(), ActError> {
    let roles = chosen
        .iter()
        .map(|role| Json::Text(role.as_str().to_owned()));
    let roles = Json::List(roles.collect());
    change(writing, kind, |named| {
        let mut choice = self::chosen(named, key);
        match project_id {
            None => put(&mut choice, "all", roles),
            Some(project_id) => {
                let mut projects = its(&choice, "projects");
                put(&mut projects, project_id, roles);
                put(&mut choice, "projects", Json::Fields(projects));
            }
        }
        put(named, key, Json::Fields(choice));
    })
}

/// A skill turned off in Althar's store goes back to every role, for when it is turned on again; its projects' choices
/// stand.
pub fn every_role(writing: &Writing<'_>, skill: &str) -> Result<(), ActError> {
    change(writing, "skill", |named| {
        let mut choice = chosen(named, skill);
        choice.retain(|(field, _)| field != "all");
        put(named, skill, Json::Fields(choice));
    })
}

/// Takes what was kept of a skill's roles out, for one taken out of Althar's store, so no other takes them up by its name.
/// That it was taken out says enough: the setting isn't said. Where the choices don't read there is none to take out.
pub fn forget_skill(writing: &Writing<'_>, skill: &str) -> Result<(), ActError> {
    let reads = |connection: &Connection| ToolRoles::read(connection).map_err(ActError::from);
    if writing.read(reads)?.0.is_none() {
        return Ok(());
    }
    keep(writing, "skill", |named| {
        named.retain(|(name, _)| name != skill)
    })
}

/// One project's mark on a server or a skill pressed out, so no role gets it there, or back in, its project's choice
/// gone and the roles for every project applying again.
pub fn set_in_project(
    writing: &Writing<'_>,
    kind: &str,
    name: &str,
    project_id: &str,
    on: bool,
) -> Result<(), ActError> {
    change(writing, kind, |named| {
        let its = named.iter().find(|(there, _)| there == name);
        // One that doesn't read stays closed to every project.
        if its.is_some_and(|(_, kept)| choice(kept).is_none()) {
            return;
        }
        let next = pressed(its.map(|(_, choice)| choice), project_id, on);
        put(named, name, next);
    })
}

/// A choice with a project pressed out of it, or back in.
fn pressed(its: Option<&Json>, project_id: &str, on: bool) -> Json {
    let mut projects: Named = (its.and_then(|choice| choice.get("projects")?.fields()))
        .unwrap_or_default()
        .to_vec();
    projects.retain(|(there, _)| there != project_id);
    if !on {
        projects.push((project_id.to_owned(), Json::List(Vec::new())));
    }
    fields! {
        "all" if its.and_then(|choice| choice.get("all")).cloned(),
        "projects" => Json::Fields(projects),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAD: &[ToolRole] = &[ToolRole::Lead];

    fn of(text: &str, name: &str) -> Vec<ToolRole> {
        ToolRoles(read(Some(text))).of("server", name, None, EVERY)
    }

    #[test]
    fn a_choice_that_does_not_read_gives_no_role_and_costs_the_others_nothing() {
        for bad in [
            r#"{"all":null}"#,
            r#"{"all":[1]}"#,
            "null",
            r#"{"projects":[]}"#,
        ] {
            let text = format!(r#"{{"server":{{"books":{bad},"mail":{{"all":["lead"]}}}}}}"#);
            assert_eq!(of(&text, "books"), [], "{bad}");
            assert_eq!(of(&text, "mail"), LEAD, "{bad}");
            assert_eq!(of(&text, "other"), EVERY, "{bad}");
            // Kept as it is while another is changed.
            let [server, _] = read(Some(&text)).expect("read");
            assert!(Json::Fields(server).text().contains(bad), "{bad}");
        }
        let text =
            r#"{"skill":{},"server":{"books":{"projects":{"p":[]},"all":["lead"],"more":1}}}"#;
        let [server, _] = read(Some(text)).expect("read");
        let kept = r#"{"books":{"all":["lead"],"projects":{"p":[]}}}"#;
        assert_eq!(Json::Fields(server).text(), kept);
    }

    #[test]
    fn a_setting_that_does_not_read_gives_no_role_anything() {
        for text in ["", "[]", r#"{"server":[]}"#] {
            assert_eq!(of(text, "books"), [], "{text}");
        }
        assert_eq!(
            ToolRoles(read(None)).of("server", "books", None, EVERY),
            EVERY
        );
    }
}
