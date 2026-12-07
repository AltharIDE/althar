//! Which presets, skills and MCP servers reach one person's sessions on one project. Setup follows where the work is:
//! the organization, then each team from the top down to the one that owns the project, then the project. At each
//! level an item is for everyone or for one function, and is required, recommended or available. The person adds their
//! own and turns off what is only recommended. A team can also give its own people items that travel with them onto
//! other teams' projects, as recommendations only.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::authorize::{Index, teams_of};
use crate::decode::{
    Decoded, array, boolean, bounded, field, id, inner, malformed, nullable, object, one_of, string,
};
use crate::js;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupKind {
    Preset,
    Skill,
    McpServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Required,
    Recommended,
    Available,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Level {
    Organization,
    Team { team: String },
    Project { project: String },
}

/// Where an item reaches: the projects the level holds, or a team's members wherever they work, as a recommendation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    Projects,
    People,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SetupItem {
    pub kind: SetupKind,
    /// What two levels' items are compared by: a skill's or server's name, a preset's name.
    pub name: String,
    /// The content digest or version the level publishes.
    pub version: String,
    pub level: Level,
    pub standing: Standing,
    /// None: for everyone at the level.
    pub function: Option<String>,
    pub reach: Spread,
}

/// An item the person added themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Added {
    pub kind: SetupKind,
    pub name: String,
    pub version: String,
}

/// The person's own: what they added, and their choices about what levels gave, by `kind:name`. On turns an available
/// item on; off turns a recommended one off. Required ignores both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub added: Vec<Added>,
    pub choices: HashMap<String, bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Level { level: Level, standing: Standing },
    Own,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Resolved {
    pub kind: SetupKind,
    pub name: String,
    pub version: String,
    pub from: Source,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unsettled {
    pub kind: SetupKind,
    pub name: String,
    /// Every version offered, with where it came from: the person picks, or a level's admins settle it.
    pub offers: Vec<Resolved>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    /// What the session gets, recorded with it.
    pub on: Vec<Resolved>,
    /// What the person could turn on, or turned off.
    pub off: Vec<Resolved>,
    pub to_settle: Vec<Unsettled>,
}

pub fn key_of(kind: SetupKind, name: &str) -> String {
    let kind = match kind {
        SetupKind::Preset => "preset",
        SetupKind::Skill => "skill",
        SetupKind::McpServer => "mcp_server",
    };
    format!("{kind}:{name}")
}

/// How close a level is: higher is closer. What a team's people bring with them sits just above the organization, so
/// the teams and the project where the work is win a clash with it.
const PEOPLE: f64 = 0.5;

pub fn resolve_setup(
    index: &Index,
    person: &str,
    project: &str,
    items: &[SetupItem],
    own: &Own,
) -> Resolution {
    let (Some(person), Some(project)) = (index.person(person), index.project(project)) else {
        return Resolution::default();
    };

    // Top down: the organization, the owning team's chain from the top, then the project.
    let chain: Vec<&String> = project
        .team
        .as_deref()
        .map_or_else(Vec::new, |team| index.ancestry(team).iter().rev().collect());
    let depth: HashMap<&str, f64> = chain
        .iter()
        .enumerate()
        .map(|(at, team)| (team.as_str(), (at + 1) as f64))
        .collect();
    let counted: HashSet<String> = teams_of(index, person).into_iter().collect();
    let functions: HashSet<&String> = person
        .project_functions
        .iter()
        .find(|entry| entry.project == project.id)
        .map_or(&person.functions, |entry| &entry.functions)
        .iter()
        .collect();

    let distance = |item: &SetupItem| -> Option<f64> {
        if item
            .function
            .as_ref()
            .is_some_and(|function| !functions.contains(function))
        {
            return None;
        }
        if item.reach == Spread::People {
            return match &item.level {
                Level::Team { team }
                    if counted.contains(team) && !depth.contains_key(team.as_str()) =>
                {
                    Some(PEOPLE)
                }
                _ => None,
            };
        }
        match &item.level {
            Level::Organization => Some(0.0),
            Level::Team { team } => depth.get(team.as_str()).copied(),
            Level::Project { project: level } => {
                (*level == project.id).then_some((chain.len() + 1) as f64)
            }
        }
    };

    // By key, in the order first met.
    let mut keys: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, Vec<(SetupItem, f64)>> = HashMap::new();
    for item in items {
        let Some(at) = distance(item) else { continue };
        let mut offered = item.clone();
        // What travels with people is a recommendation, never imposed on another team's project.
        if item.reach == Spread::People && item.standing == Standing::Required {
            offered.standing = Standing::Recommended;
        }
        let key = key_of(item.kind, &item.name);
        let offers = by_key.entry(key.clone()).or_insert_with(|| {
            keys.push(key);
            Vec::new()
        });
        offers.push((offered, at));
    }
    for added in &own.added {
        let key = key_of(added.kind, &added.name);
        if !by_key.contains_key(&key) {
            by_key.insert(key.clone(), Vec::new());
            keys.push(key);
        }
    }

    let resolved = |item: &SetupItem| Resolved {
        kind: item.kind,
        name: item.name.clone(),
        version: item.version.clone(),
        from: Source::Level {
            level: item.level.clone(),
            standing: item.standing,
        },
    };
    let own_item = |added: &Added| Resolved {
        kind: added.kind,
        name: added.name.clone(),
        version: added.version.clone(),
        from: Source::Own,
    };

    let mut resolution = Resolution::default();
    for key in &keys {
        let offers = &by_key[key];
        let added = own
            .added
            .iter()
            .find(|entry| key_of(entry.kind, &entry.name) == *key);
        let mut required: Vec<&(SetupItem, f64)> = offers
            .iter()
            .filter(|(item, _)| item.standing == Standing::Required)
            .collect();
        required.sort_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((winner, _)) = required.first() {
            // The furthest level that requires it wins: an organization's requirement isn't overridden by a team's.
            resolution.on.push(resolved(winner));
            let mut versions: HashSet<&str> = required
                .iter()
                .map(|(item, _)| item.version.as_str())
                .collect();
            let differs = added.filter(|added| added.version != winner.version);
            if let Some(added) = differs {
                versions.insert(&added.version);
            }
            if versions.len() > 1 {
                resolution.to_settle.push(Unsettled {
                    kind: winner.kind,
                    name: winner.name.clone(),
                    offers: required
                        .iter()
                        .map(|(item, _)| resolved(item))
                        .chain(differs.map(own_item))
                        .collect(),
                });
            }
            continue;
        }
        if let Some(added) = added {
            resolution.on.push(own_item(added));
            continue;
        }
        // Otherwise the closest level wins; two offers at that same level that differ are for someone to settle.
        let closest = offers
            .iter()
            .map(|(_, at)| *at)
            .fold(f64::NEG_INFINITY, f64::max);
        let nearest: Vec<&SetupItem> = offers
            .iter()
            .filter(|(_, at)| *at == closest)
            .map(|(item, _)| item)
            .collect();
        let Some(winner) = nearest.first() else {
            continue;
        };
        if nearest
            .iter()
            .map(|item| item.version.as_str())
            .collect::<HashSet<_>>()
            .len()
            > 1
        {
            resolution.to_settle.push(Unsettled {
                kind: winner.kind,
                name: winner.name.clone(),
                offers: nearest.iter().map(|item| resolved(item)).collect(),
            });
        }
        let choice = own.choices.get(key).copied();
        let wanted = if winner.standing == Standing::Recommended {
            choice != Some(false)
        } else {
            choice == Some(true)
        };
        if wanted {
            resolution.on.push(resolved(winner))
        } else {
            resolution.off.push(resolved(winner))
        }
    }

    let order = |a: SetupKind, a_name: &str, b: SetupKind, b_name: &str| {
        js::order(&key_of(a, a_name), &key_of(b, b_name))
    };
    resolution
        .on
        .sort_by(|a, b| order(a.kind, &a.name, b.kind, &b.name));
    resolution
        .off
        .sort_by(|a, b| order(a.kind, &a.name, b.kind, &b.name));
    resolution
        .to_settle
        .sort_by(|a, b| order(a.kind, &a.name, b.kind, &b.name));
    resolution
}

const KINDS: &[(&str, SetupKind)] = &[
    ("preset", SetupKind::Preset),
    ("skill", SetupKind::Skill),
    ("mcp_server", SetupKind::McpServer),
];

fn name(value: &Value, at: &str) -> Decoded<String> {
    bounded(value, at, 1, 200)
}

pub fn decode_item(value: &Value, at: &str) -> Decoded<SetupItem> {
    let map = object(value, at)?;
    let level_at = inner(at, "level");
    let level = object(field(map, "level", at)?, &level_at)?;
    let level = match level.get("kind").and_then(Value::as_str) {
        Some("organization") => Level::Organization,
        Some("team") => Level::Team {
            team: id(
                field(level, "team", &level_at)?,
                &inner(&level_at, "team"),
                "team",
            )?,
        },
        Some("project") => Level::Project {
            project: id(
                field(level, "project", &level_at)?,
                &inner(&level_at, "project"),
                "proj",
            )?,
        },
        _ => {
            return malformed(
                &inner(&level_at, "kind"),
                "not the organization, a team or a project",
            );
        }
    };
    Ok(SetupItem {
        kind: one_of(field(map, "kind", at)?, &inner(at, "kind"), KINDS)?,
        name: name(field(map, "name", at)?, &inner(at, "name"))?,
        version: name(field(map, "version", at)?, &inner(at, "version"))?,
        level,
        standing: one_of(
            field(map, "standing", at)?,
            &inner(at, "standing"),
            &[
                ("required", Standing::Required),
                ("recommended", Standing::Recommended),
                ("available", Standing::Available),
            ],
        )?,
        function: nullable(
            field(map, "function", at)?,
            &inner(at, "function"),
            |v, at| id(v, at, "fn"),
        )?,
        reach: one_of(
            field(map, "reach", at)?,
            &inner(at, "reach"),
            &[("projects", Spread::Projects), ("people", Spread::People)],
        )?,
    })
}

/// The person's own, with their choices as `[key, on]` pairs, as a Map's entries.
pub fn decode_own(value: &Value, at: &str) -> Decoded<Own> {
    let map = object(value, at)?;
    let added = array(field(map, "added", at)?, &inner(at, "added"), |v, at| {
        let map = object(v, at)?;
        Ok(Added {
            kind: one_of(field(map, "kind", at)?, &inner(at, "kind"), KINDS)?,
            name: string(field(map, "name", at)?, &inner(at, "name"))?,
            version: string(field(map, "version", at)?, &inner(at, "version"))?,
        })
    })?;
    let choices = array(
        field(map, "choices", at)?,
        &inner(at, "choices"),
        |v, at| match v.as_array().map(Vec::as_slice) {
            Some([key, on]) => Ok((string(key, at)?, boolean(on, at)?)),
            _ => malformed(at, "not a key and whether it is on"),
        },
    )?;
    Ok(Own {
        added,
        choices: choices.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::list::decode_list;
    use crate::list::fixtures::{id, northbank};

    fn item(name: &str, level: Value, over: Value) -> SetupItem {
        let mut value = json!({ "kind": "skill", "name": name, "version": "v1", "level": level, "standing": "recommended",
                                "function": null, "reach": "projects" });
        for (key, inner) in over.as_object().unwrap() {
            value[key] = inner.clone();
        }
        decode_item(&value, "").unwrap()
    }

    #[test]
    fn lets_the_furthest_requirement_win_and_the_closest_level_otherwise() {
        let index = Index::new(decode_list(&northbank(), "").unwrap());
        let org = json!({ "kind": "organization" });
        let fx = json!({ "kind": "team", "team": id("team", 2) });
        let project = json!({ "kind": "project", "project": id("proj", 1) });
        let items = [
            item(
                "lint",
                org.clone(),
                json!({ "standing": "required", "version": "org" }),
            ),
            item(
                "lint",
                fx,
                json!({ "standing": "required", "version": "fx" }),
            ),
            item("style", org, json!({ "version": "org" })),
            item(
                "style",
                project,
                json!({ "version": "project", "standing": "available" }),
            ),
        ];
        let result = resolve_setup(
            &index,
            &id("act", 3),
            &id("proj", 1),
            &items,
            &Own::default(),
        );
        assert_eq!(
            result
                .on
                .iter()
                .map(|r| r.version.as_str())
                .collect::<Vec<_>>(),
            ["org"]
        );
        assert_eq!(
            result
                .off
                .iter()
                .map(|r| r.version.as_str())
                .collect::<Vec<_>>(),
            ["project"]
        );
        assert_eq!(
            result
                .to_settle
                .iter()
                .map(|u| u.name.as_str())
                .collect::<Vec<_>>(),
            ["lint"]
        );
    }

    fn on(result: &Resolution) -> Vec<(&str, &str, &Source)> {
        result
            .on
            .iter()
            .map(|r| (r.name.as_str(), r.version.as_str(), &r.from))
            .collect()
    }

    #[test]
    fn what_a_team_gives_its_people_goes_with_them_as_a_recommendation() {
        let index = Index::new(decode_list(&northbank(), "").unwrap());
        let org = json!({ "kind": "organization" });
        let studio = json!({ "kind": "team", "team": id("team", 4) });
        let fx = json!({ "kind": "team", "team": id("team", 2) });
        let items = [
            item("lint", org, json!({ "version": "org" })),
            item(
                "lint",
                studio,
                json!({ "version": "studio", "standing": "required", "reach": "people" }),
            ),
            item(
                "fmt",
                fx,
                json!({ "version": "fx", "standing": "required", "reach": "people" }),
            ),
        ];
        // Sofia, of Design Studio, on FX Manager's project: her team's item beats the organization's, as a
        // recommendation only; FX Manager's people's item isn't hers.
        let sofia = resolve_setup(
            &index,
            &id("act", 4),
            &id("proj", 1),
            &items,
            &Own::default(),
        );
        let recommended = Source::Level {
            level: Level::Team {
                team: id("team", 4),
            },
            standing: Standing::Recommended,
        };
        assert_eq!(on(&sofia), [("lint", "studio", &recommended)]);
        assert!(sofia.off.is_empty() && sofia.to_settle.is_empty());
        // On their own team's project, what FX Manager gives its people doesn't come again by them.
        let ana = resolve_setup(
            &index,
            &id("act", 2),
            &id("proj", 1),
            &items,
            &Own::default(),
        );
        assert_eq!(
            on(&ana).iter().map(|(name, ..)| *name).collect::<Vec<_>>(),
            ["lint"]
        );
    }

    #[test]
    fn the_persons_own_wins_unless_a_level_requires_another_version() {
        let index = Index::new(decode_list(&northbank(), "").unwrap());
        let org = json!({ "kind": "organization" });
        let items = [
            item(
                "lint",
                org.clone(),
                json!({ "standing": "required", "version": "org" }),
            ),
            item("style", org, json!({ "version": "org" })),
        ];
        let added = |name: &str| Added {
            kind: SetupKind::Skill,
            name: name.into(),
            version: "own".into(),
        };
        let own = Own {
            added: vec![added("lint"), added("style"), added("mine")],
            choices: HashMap::new(),
        };
        let result = resolve_setup(&index, &id("act", 2), &id("proj", 1), &items, &own);
        let required = Source::Level {
            level: Level::Organization,
            standing: Standing::Required,
        };
        assert_eq!(
            on(&result),
            [
                ("lint", "org", &required),
                ("mine", "own", &Source::Own),
                ("style", "own", &Source::Own)
            ]
        );
        // What the organization requires is used, and the person's other version is theirs to take up with it.
        assert_eq!(result.to_settle.len(), 1);
        assert_eq!(
            result.to_settle[0]
                .offers
                .iter()
                .map(|r| r.version.as_str())
                .collect::<Vec<_>>(),
            ["org", "own"]
        );
    }

    #[test]
    fn two_versions_offered_at_the_same_level_are_for_someone_to_settle() {
        let index = Index::new(decode_list(&northbank(), "").unwrap());
        let org = json!({ "kind": "organization" });
        let items = [
            item("zed", org.clone(), json!({ "version": "x" })),
            item("zed", org.clone(), json!({ "version": "y" })),
            item("fmt", org.clone(), json!({ "version": "a" })),
            item("fmt", org, json!({ "version": "b" })),
        ];
        let result = resolve_setup(
            &index,
            &id("act", 2),
            &id("proj", 1),
            &items,
            &Own::default(),
        );
        // The first offered goes on meanwhile; what's to settle is in key order, as the TypeScript sorted it.
        assert_eq!(
            on(&result)
                .iter()
                .map(|(name, version, _)| (*name, *version))
                .collect::<Vec<_>>(),
            [("fmt", "a"), ("zed", "x")]
        );
        assert_eq!(
            result
                .to_settle
                .iter()
                .map(|u| (u.name.as_str(), u.offers.len()))
                .collect::<Vec<_>>(),
            [("fmt", 2), ("zed", 2)]
        );
    }

    #[test]
    fn says_what_is_wrong_with_an_item() {
        let base = json!({ "kind": "skill", "name": "lint", "version": "v1", "level": { "kind": "organization" },
                           "standing": "recommended", "function": null, "reach": "projects" });
        for (key, value, said) in [
            (
                "level",
                json!({ "kind": "team", "team": "markets" }),
                "level.team: not a team id",
            ),
            (
                "level",
                json!({ "kind": "project", "project": id("team", 1) }),
                "level.project: not a proj id",
            ),
            (
                "level",
                json!({ "kind": "home" }),
                "level.kind: not the organization, a team or a project",
            ),
            ("standing", json!("mandatory"), "standing: not one it knows"),
            ("function", json!("Frontend"), "function: not a fn id"),
            ("reach", json!("everyone"), "reach: not one it knows"),
        ] {
            let mut item = base.clone();
            item[key] = value;
            assert_eq!(decode_item(&item, "").unwrap_err().0, said);
        }
    }

    #[test]
    fn reads_the_persons_own_choices_as_a_maps_entries() {
        let own = decode_own(
            &json!({ "added": [], "choices": [["skill:a", true], ["skill:a", false]] }),
            "",
        )
        .unwrap();
        assert_eq!(own.choices.get("skill:a"), Some(&false));
        assert!(decode_own(&json!({ "added": [], "choices": [["skill:a"]] }), "").is_err());
    }
}
