//! What a task's card says of the person's presets (packages/runtime/src/agents/models/presets.ts, `presetOfPlan` and
//! `presetOfferOn`): the one its plan's parts are, by name, and the offer to keep those parts as one.

use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::preset_parts::{of_plan, parts_json};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{
    PresetParts, PresetPartsChecked, PresetPartsFolder, PresetPartsShelf, TaskEnd,
};
use rusqlite::Connection;

use crate::json::{decoded, parse};

const SMALL_CHANGE: &str = "Small change";
const CHANGE: &str = "Change";

/// The built-in presets in their order, by what tells their plans apart: none names who leads it, tuned or not.
fn built_in() -> [(&'static str, PresetParts); 5] {
    use PresetPartsChecked::{Before, None as Unchecked};
    use PresetPartsFolder::{Copy, Worktree};
    use PresetPartsShelf::{Board, Scratch};
    let of = |folder, checked, shelf, end: Option<TaskEnd>, reviews: Option<bool>| PresetParts {
        folder,
        checked,
        end,
        shelf,
        lead: None,
        reviewer: None,
        effort: None,
        reviewer_effort: None,
        brief: String::new(),
        reviews,
        extra: Default::default(),
    };
    let none = Some(TaskEnd::None);
    [
        ("Chat", of(Copy, Unchecked, Scratch, none, None)),
        (CHANGE, of(Worktree, Before, Board, None, None)),
        (SMALL_CHANGE, of(Worktree, Before, Board, None, None)),
        ("Review a PR", of(Copy, Unchecked, Board, none, Some(true))),
        ("Prototype", of(Worktree, Unchecked, Board, none, None)),
    ]
}

/// Whether what either leaves open or both say is the same.
fn agrees<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// Whether two sets of parts have one shape: where they work, how they're checked and end, where they sit, and their
/// kind; whoever leads them.
fn shaped(a: &PresetParts, b: &PresetParts) -> bool {
    a.folder == b.folder
        && a.checked == b.checked
        && agrees(&a.end, &b.end)
        && a.shelf == b.shelf
        && a.reviews.unwrap_or(false) == b.reviews.unwrap_or(false)
}

/// Whether a preset's parts and a plan's are alike, their lead and reviewer too where both name one.
fn alike(a: &PresetParts, b: &PresetParts) -> bool {
    shaped(a, b) && agrees(&a.lead, &b.lead) && agrees(&a.reviewer, &b.reviewer)
}

/// The person's own presets in a project, by name, the first saved first.
fn own(connection: &Connection, project_id: &str) -> Result<Vec<(String, PresetParts)>, ReadError> {
    let kept: Vec<(String, String)> = rows(
        connection,
        "SELECT name, parts FROM presets WHERE builtin = 0 AND (project_id IS NULL OR project_id = ?1) ORDER BY created_at, rowid",
        [project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok((kept.into_iter())
        .filter_map(|(name, parts)| Some((name, decoded(Some(&parse(&parts)))?)))
        .collect())
}

/// The preset a plan's card names: the one it was planned from, while its parts still have that preset's shape; else the
/// one its parts are, the person's own first; Change where none fits. A small change is one by its own mark. None where
/// the plan is gone.
pub fn of_a_plan(connection: &Connection, plan_id: &str) -> Result<Option<String>, ReadError> {
    let plan: Option<(String, String, Option<String>)> = first(
        connection,
        "SELECT p.project_id, p.parameters, k.shelf FROM task_plans p JOIN tasks k ON k.id = p.task_id WHERE p.id = ?1",
        [plan_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((project_id, parameters, shelf)) = plan else {
        return Ok(None);
    };
    let own = own(connection, &project_id)?;
    Ok(Some(named(&own, &parameters, shelf.as_deref())))
}

/// The name of the preset a plan is, of the person's own presets in its project and those built in, by its parameters and
/// where its task sits.
pub fn named(own: &[(String, PresetParts)], parameters: &str, shelf: Option<&str>) -> String {
    let mut plan = Json::parse(parameters).unwrap_or(Json::Null);
    if plan.get("smallChange") == Some(&Json::Bool(true)) {
        return SMALL_CHANGE.to_owned();
    }
    // A card reads an ending its plan doesn't say as an empty one, so one kept here reads as its branch's alone.
    if plan.text_of("end").is_none() {
        plan.set_before("end", "", &[]);
    }
    let parts = of_plan(&plan, shelf, "");
    let built = built_in();
    let recorded = js::trim(plan.text_of("preset").unwrap_or_default()).to_lowercase();
    let from = (built.iter().map(|(name, parts)| (*name, parts)))
        .chain(own.iter().map(|(name, parts)| (name.as_str(), parts)))
        .find(|(name, _)| !recorded.is_empty() && name.to_lowercase() == recorded)
        .filter(|(name, its)| *name != SMALL_CHANGE && shaped(its, &parts));
    let is = || {
        (own.iter().map(|(name, parts)| (name.as_str(), parts)))
            .chain(built.iter().map(|(name, parts)| (*name, parts)))
            .find(|(_, its)| alike(its, &parts))
    };
    from.or_else(is).map_or(CHANGE, |(name, _)| name).to_owned()
}

/// What a task's card offers to keep as a preset, while it does: the name and parts, the built-in preset they nearly are,
/// and, once kept from it, the preset kept, for Undo. None where nothing was offered on it, or the person said not to.
pub fn offer_on(connection: &Connection, task_id: &str) -> Result<Option<Json>, ReadError> {
    let events: Vec<(String, String)> = rows(
        connection,
        "SELECT type, payload FROM record_events WHERE aggregate_type = 'project'
      AND aggregate_id = (SELECT project_id FROM tasks WHERE id = ?1)
      AND type IN ('project.preset_offered', 'project.preset_declined') AND json_extract(payload, '$.taskId') = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if (events.iter()).any(|(kind, _)| kind == "project.preset_declined") {
        return Ok(None);
    }
    let Some(offered) = events.first().and_then(|(_, said)| Json::parse(said).ok()) else {
        return Ok(None);
    };
    let (Some(name), Some(signature)) = (offered.text_of("name"), offered.text_of("signature"))
    else {
        return Ok(None);
    };
    let Some(parts) = decoded::<PresetParts>(Some(&parse(signature))) else {
        return Ok(None);
    };
    let near = offered.text_of("preset").map(|preset| {
        fields! { "preset" => preset, "differs" => offered.text_of("differs").unwrap_or_default() }
    });
    let kept: Option<(String, String)> = first(
        connection,
        "SELECT id, name FROM presets WHERE from_task_id = ?1 AND builtin = 0 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Some(fields! {
        "name" => name,
        "parts" => parts_json(&parts),
        "near" if near,
        "kept" if kept.map(|(id, name)| fields! { "id" => id, "name" => name }),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = r#""steps":[{"key":"implement","agentId":"codex","model":"one"},{"key":"review","agentId":"claude","model":null,"skipped":true}]"#;
    const PARTS: &str = r#"{"folder":"worktree","checked":"none","shelf":"board","lead":"codex/one","reviewer":null,"brief":""}"#;

    /// A store of a task and its plan, with only what its presets are read from.
    fn store(more: &str) -> Connection {
        let store = Connection::open_in_memory().unwrap();
        store
            .execute_batch(
                "CREATE TABLE tasks (id TEXT, project_id TEXT, shelf TEXT);
                CREATE TABLE task_plans (id TEXT, project_id TEXT, task_id TEXT, parameters TEXT);
                CREATE TABLE presets (id TEXT, name TEXT, parts TEXT, builtin INTEGER DEFAULT 0, project_id TEXT,
                  from_task_id TEXT, created_at TEXT);
                CREATE TABLE record_events (aggregate_type TEXT, aggregate_id TEXT, type TEXT, payload TEXT);
                INSERT INTO tasks VALUES ('task_a', 'proj_a', NULL);",
            )
            .unwrap();
        store
            .execute(
                "INSERT INTO task_plans VALUES ('plan_a', 'proj_a', 'task_a', ?1)",
                [format!("{{{PLAN}{more}}}")],
            )
            .unwrap();
        store
    }

    fn save(store: &Connection, id: &str, name: &str, project: Option<&str>, from: Option<&str>) {
        store
            .execute(
                "INSERT INTO presets (id, name, parts, project_id, from_task_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1)",
                (id, name, PARTS, project, from),
            )
            .unwrap();
    }

    fn name_of(store: &Connection) -> String {
        of_a_plan(store, "plan_a").unwrap().unwrap()
    }

    #[test]
    fn a_plan_is_the_preset_its_parts_are_the_persons_own_first() {
        let store = store("");
        assert_eq!(name_of(&store), "Prototype");
        save(&store, "1", "Elsewhere", Some("proj_b"), None);
        assert_eq!(name_of(&store), "Prototype");
        save(&store, "2", "Mine", Some("proj_a"), None);
        assert_eq!(name_of(&store), "Mine");
        assert_eq!(of_a_plan(&store, "plan_b").unwrap(), None);
    }

    #[test]
    fn a_plan_is_the_preset_it_was_planned_from_while_it_keeps_its_shape() {
        let kept = store(r#","preset":" PROTOTYPE ""#);
        save(&kept, "1", "Mine", None, None);
        assert_eq!(name_of(&kept), "Prototype");
        let left = store(r#","preset":"Prototype","endChosen":true,"end":"draft""#);
        assert_eq!(name_of(&left), CHANGE);
        assert_eq!(name_of(&store(r#","smallChange":true"#)), SMALL_CHANGE);
        assert_eq!(name_of(&store(r#","preset":"small change""#)), "Prototype");
    }

    #[test]
    fn an_offer_stands_until_it_is_declined_and_says_what_was_kept_from_it() {
        let store = store("");
        assert!(offer_on(&store, "task_a").unwrap().is_none());
        let said = |kind: &str, payload: String| {
            store
                .execute(
                    "INSERT INTO record_events VALUES ('project', 'proj_a', ?1, ?2)",
                    (kind, payload),
                )
                .unwrap();
        };
        let offer = fields! { "signature" => PARTS, "name" => "No review", "taskId" => "task_a", "preset" => CHANGE, "differs" => "less" };
        said("project.preset_offered", offer.text());
        let text = || {
            offer_on(&store, "task_a")
                .unwrap()
                .map(|offer| offer.text())
        };
        let offered = format!(
            r#"{{"name":"No review","parts":{PARTS},"near":{{"preset":"Change","differs":"less"}}"#
        );
        assert_eq!(text(), Some(format!("{offered}}}")));
        save(&store, "pst_a", "Mine", None, Some("task_a"));
        assert_eq!(
            text(),
            Some(format!(
                r#"{offered},"kept":{{"id":"pst_a","name":"Mine"}}}}"#
            ))
        );
        said(
            "project.preset_declined",
            r#"{"taskId":"task_a"}"#.to_owned(),
        );
        assert_eq!(text(), None);
    }
}
