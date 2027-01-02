//! The project, as project_overview gives it and a brief says it: its repositories, how many tasks it has, and its rules.

use althar_record::rusqlite::{Connection, params};
use althar_rt_place::policy::rules::ProjectRules;
use althar_rt_place::roles::with_role;
use althar_rt_place::task_kinds::aside_in;
use althar_rt_store::device::this_device;
use althar_rt_store::notes::{Note, say_notes};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_rules::context::say_rules;

/// The project: its repositories, how many tasks it has, and its rules, as they stand.
pub fn project_overview(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
    rules: &ProjectRules,
) -> Result<String, ReadError> {
    let name: Option<String> = first(
        connection,
        "SELECT name FROM projects WHERE id = ?1",
        [project_id],
        |row| row.get(0),
    )?;
    let repositories = rows(
        connection,
        "SELECT b.display_name AS name, b.role, b.default_base_ref AS base, b.folder AS within, l.path FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
      WHERE b.project_id = ?1 AND b.detached_at IS NULL
      ORDER BY b.created_at, b.rowid",
        params![project_id, instance.device_id],
        |row| {
            let (name, role): (String, String) = (row.get(0)?, row.get(1)?);
            let (base, within): (Option<String>, Option<String>) = (row.get(2)?, row.get(3)?);
            let path: String = row.get(4)?;
            let named = with_role(&name, &role);
            let base = base.as_deref().unwrap_or("main");
            let within = within.map_or_else(String::new, |within| format!("; the project is its folder {within}"));
            Ok(format!("- {named} ({base}), on {} at {path}{within}", this_device()))
        },
    )?;
    // Asides are chats on Scratch, not tasks: none is counted.
    let counts: Option<(Option<i64>, Option<i64>)> = first(
        connection,
        &format!(
            "SELECT sum(k.state = 'open') AS open, sum(k.state = 'draft') AS drafts FROM tasks k
      WHERE k.project_id = ?1 AND NOT {}",
            aside_in("k")
        ),
        [project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (open, drafts) = counts.unwrap_or_default();
    let (open, drafts) = (open.unwrap_or(0), drafts.unwrap_or(0));
    Ok([
        format!("Project: {}", name.unwrap_or_default()),
        format!("Repositories:\n{}", repositories.join("\n")),
        format!("Tasks: {open} open, {drafts} planned and not yet started."),
        format!("Rules: {}", say_rules(&rules.rule_set())),
    ]
    .join("\n\n"))
}

/// The project's notes, as a brief holds them.
pub fn notes_section(notes: &[Note]) -> String {
    if notes.is_empty() {
        "The project has no notes yet.".to_owned()
    } else {
        format!(
            "The project's notes: decisions the person made that the code doesn't show. Go by them.\n{}",
            say_notes(notes)
        )
    }
}
