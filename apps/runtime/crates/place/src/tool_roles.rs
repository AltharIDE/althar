//! Which roles get each server or skill, where the person changed it: for every project, and for a project of their
//! choosing (packages/runtime/src/agents/tools/agentTools.ts, `setToolInProject`,
//! `setToolRoles`). Kept as one setting.

use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use rusqlite::Connection;

use crate::settings;

/// What the person chose of a server or a skill: the roles that get it in every project, and in each they chose for.
type Named = Vec<(String, Json)>;

/// The kinds of thing chosen for, in the order they are kept.
const KINDS: [&str; 2] = ["server", "skill"];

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

/// The choices of each kind; none at all where the setting doesn't read.
fn read(text: Option<&str>) -> [Named; 2] {
    let kept = text.and_then(|text| Json::parse(text).ok());
    let of = |kind: &str| -> Option<Named> {
        (kept.as_ref()?.get(kind)?.fields()?.iter())
            .map(|(name, value)| Some((name.clone(), choice(value)?)))
            .collect()
    };
    let [server, skill] = KINDS.map(of);
    match (server, skill) {
        (Some(server), Some(skill)) => [server, skill],
        _ => Default::default(),
    }
}

/// Puts a named value where it stands, or last.
fn put(named: &mut Named, name: &str, value: Json) {
    match named.iter_mut().find(|(there, _)| there == name) {
        Some((_, there)) => *there = value,
        None => named.push((name.to_owned(), value)),
    }
}

/// What is kept of the choices.
fn kept(connection: &Connection) -> Result<Option<String>, ReadError> {
    let sql = "SELECT value FROM settings WHERE key = ?1";
    first(connection, sql, [settings::AGENT_TOOLS.0], |row| row.get(0))
}

/// Whether the person chose who gets one of them.
pub fn are_chosen(connection: &Connection) -> Result<bool, ReadError> {
    let chosen = read(kept(connection)?.as_deref());
    Ok(chosen.iter().any(|named| !named.is_empty()))
}

/// Changes the choice kept of a server or a skill, by its name, and says the setting changed.
fn rechoose(
    writing: &Writing<'_>,
    kind: &str,
    name: &str,
    change: impl Fn(Option<&Json>) -> Json,
) -> Result<(), ActError> {
    let kept = writing.read(|connection| kept(connection).map_err(ActError::from))?;
    let mut roles = read(kept.as_deref());
    for (of, named) in KINDS.iter().zip(&mut roles) {
        if *of == kind {
            let its = named.iter().find(|(there, _)| there == name);
            let next = change(its.map(|(_, choice)| choice));
            put(named, name, next);
        }
    }
    let [server, skill] = roles;
    let text = fields! { "server" => Json::Fields(server), "skill" => Json::Fields(skill) }.text();
    settings::keep(writing, settings::AGENT_TOOLS, Some(text))?;
    Ok(settings::say(writing, "agentTools")?)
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
    rechoose(writing, kind, name, |its| pressed(its, project_id, on))
}

/// The roles that get a server, in every project or, by its id, in one: a repository's own server is kept by the
/// repository's name before its own, so one of that name elsewhere has its own choice (`toolKey`).
pub fn set_server_roles(
    writing: &Writing<'_>,
    name: &str,
    roles: Vec<String>,
    project_id: Option<&str>,
    repository: Option<&str>,
) -> Result<(), ActError> {
    let key = match repository {
        None => name.to_owned(),
        Some(repository) => format!("@{repository}/{name}"),
    };
    rechoose(writing, "server", &key, |its| {
        chosen(its, roles.clone(), project_id)
    })
}

/// A choice with other roles, for every project or for one.
fn chosen(its: Option<&Json>, roles: Vec<String>, project_id: Option<&str>) -> Json {
    let mut next: Named = its.and_then(Json::fields).unwrap_or_default().to_vec();
    let Some(project_id) = project_id else {
        put(&mut next, "all", roles.into());
        return Json::Fields(next);
    };
    let projects = its.and_then(|choice| choice.get("projects")?.fields());
    let mut projects: Named = projects.unwrap_or_default().to_vec();
    put(&mut projects, project_id, roles.into());
    put(&mut next, "projects", Json::Fields(projects));
    Json::Fields(next)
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

    #[test]
    fn a_setting_that_does_not_read_is_none_of_it() {
        let read = |text| read(Some(text)).map(|named| Json::Fields(named).text());
        assert_eq!(
            read(
                r#"{"skill":{},"server":{"books":{"projects":{"p":[]},"all":["lead"],"more":1}}}"#
            ),
            [
                r#"{"books":{"all":["lead"],"projects":{"p":[]}}}"#.to_owned(),
                "{}".to_owned()
            ]
        );
        for text in [
            "",
            "[]",
            r#"{"server":{}}"#,
            r#"{"server":{"books":{"all":null}},"skill":{}}"#,
            r#"{"server":{"books":{"all":[1]}},"skill":{"notes":{}}}"#,
        ] {
            assert_eq!(read(text), ["{}", "{}"], "{text}");
        }
    }
}
