//! A project's settings, by what each is about (the renderer's `projectSettings/sections.ts`), as its Settings view lists
//! them down its side and its address names them: what it is, and what its code and issues are; how its tasks start, go
//! and end; what its agents may do, and what it runs; then the person's own instructions for its agents, and what its
//! coordinator keeps.

use althar_kit::foundations::IconName;
use althar_words::words;

/// The sections in their groups, a little apart down the side.
pub const PROJECT_GROUPS: [&[&str]; 3] = [
    &["general", "code"],
    &["tasks", "rules", "running"],
    &["instructions", "notes"],
];

/// The section Settings opens on, where nothing asks for another.
pub const FIRST_PROJECT_SECTION: &str = "general";

/// A section's name and icon.
pub fn section_text(section: &str) -> (&'static str, IconName) {
    let t = &words().app.settings.project_sections;
    match section {
        "code" => (t.code, IconName::Plug),
        "tasks" => (t.tasks, IconName::Work),
        "rules" => (t.rules, IconName::Lock),
        "running" => (t.running, IconName::Play),
        "instructions" => (t.instructions, IconName::Pencil),
        "notes" => (t.notes, IconName::Quote),
        _ => (t.general, IconName::Gear),
    }
}
